//! Where a file plays: in browsers, on what Apple makes, on televisions, in programs that cut films, and in chats.

use crate::media::types::{Format, FpsMode, Report, Scan};
use crate::media::unless_zero;
use glint_plugin::page::Cell;
use glint_plugin::{format, js, say};

/// Where a file is to be played.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// In browsers.
    Web,
    /// With `QuickTime`, on a Mac or an iPhone.
    Apple,
    /// On a television, by itself or through Plex and the like.
    Tv,
    /// In a program that cuts films.
    Editing,
    /// In a chat.
    Messaging,
}

/// How well that goes, from well to not at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    /// It plays.
    Pass,
    /// It plays, but not everywhere.
    Warn,
    /// It doesn't.
    Fail,
}

/// What there is to say about a file and one target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    /// How well it goes.
    pub status: Status,
    /// Why. There is always something.
    pub reasons: Vec<String>,
}

impl Target {
    /// All of them.
    pub const ALL: [Self; 5] = [Self::Web, Self::Apple, Self::Tv, Self::Editing, Self::Messaging];

    /// What it is called on a page.
    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Web => say!("Web & Browsers"),
            Self::Apple => say!("Apple & QuickTime"),
            Self::Tv => say!("TV & Direct Play"),
            Self::Editing => say!("Video Editing (NLE)"),
            Self::Messaging => say!("Messaging & Chat"),
        }
    }

    /// What it is called where it is chosen.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Web => "web",
            Self::Apple => "apple",
            Self::Tv => "tv",
            Self::Editing => "editing",
            Self::Messaging => "messaging",
        }
    }

    /// Whether a file plays there.
    #[must_use]
    pub fn judge(self, report: &Report) -> Verdict {
        let mut found = Findings::default();
        let fine = match self {
            Self::Web => web(report, &mut found),
            Self::Apple => apple(report, &mut found),
            Self::Tv => television(report, &mut found),
            Self::Editing => editing(report, &mut found),
            Self::Messaging => messaging(report, &mut found),
        };
        let status = found.0.iter().map(|(status, _)| *status).max();
        let reasons: Vec<String> = found.0.into_iter().map(|(_, reason)| reason).collect();
        Verdict {
            status: status.unwrap_or(Status::Pass),
            reasons: if reasons.is_empty() { vec![fine] } else { reasons },
        }
    }
}

impl Status {
    /// As a small label.
    #[must_use]
    pub fn chip(self) -> Cell {
        match self {
            Self::Pass => Cell::chip(say!("Ready")).tone("good"),
            Self::Warn => Cell::chip(say!("Caution")).tone("warn"),
            Self::Fail => Cell::chip(say!("Incompatible")).tone("bad"),
        }
    }
}

/// What is in the way.
#[derive(Default)]
struct Findings(Vec<(Status, String)>);

impl Findings {
    fn warn(&mut self, reason: String) {
        self.0.push((Status::Warn, reason));
    }

    fn fail(&mut self, reason: String) {
        self.0.push((Status::Fail, reason));
    }
}

/// Whether the pictures are those of H.264 with more than eight bits for a color, which hardly anything plays.
fn is_deep_h264(report: &Report) -> bool {
    let is_deep = |bits: Option<f64>| bits.unwrap_or(8.0) > 8.0;
    let video = report.video.first();
    video.is_some_and(|video| video.codec.contains("H.264") && is_deep(video.bit_depth))
}

/// Which colors the pictures have for a part of their pixels only, unless they are as usual.
fn unusual_chroma(report: &Report) -> Option<&String> {
    let chroma = report.video.first()?.chroma.as_ref()?;
    (!chroma.is_empty() && chroma != "4:2:0").then_some(chroma)
}

fn web(report: &Report, found: &mut Findings) -> String {
    use Format::{Flac, Mp3, Mp4, Ogg, Wav, WebM};
    let format = report.container.format;
    if !matches!(format, Mp4 | WebM | Mp3 | Ogg | Wav | Flac) {
        found.fail(say!(
            "Container {format} is not natively supported in most browsers",
            format = format.name()
        ));
    }
    if report.container.is_fast == Some(false) {
        found.warn(say!(
            "The moov header sits at the end, delaying playback start over HTTP"
        ));
    }
    if let Some(video) = report.video.first() {
        if video.codec.contains("HEVC") {
            found.warn(say!("HEVC playback depends on browser and OS hardware decoder support"));
        } else if !video.codec.contains("H.264") && !matches!(video.codec.as_str(), "VP9" | "VP8" | "AV1") {
            found.fail(say!(
                "Video codec {codec} is not supported in standard web browsers",
                codec = &video.codec
            ));
        }
        if is_deep_h264(report) {
            found.fail(say!("10-bit H.264 fails in most browser decoders"));
        }
        if let Some(chroma) = unusual_chroma(report) {
            found.warn(say!(
                "Chroma {chroma} can fail on hardware-accelerated browser playback",
                chroma = chroma
            ));
        }
    }
    if let Some(audio) = report.audio.first() {
        let is_known = matches!(audio.codec.as_str(), "AAC" | "Opus" | "Vorbis" | "MP3" | "FLAC");
        if !is_known && !audio.codec.starts_with("PCM") {
            found.fail(say!(
                "Audio codec {codec} is rarely playable in web browsers",
                codec = &audio.codec
            ));
        }
    }
    say!("Plays natively in modern desktop and mobile browsers")
}

fn apple(report: &Report, found: &mut Findings) -> String {
    use Format::{Aac, Aiff, Caf, Flac, Mp3, Mp4, QuickTime, Wav};
    let format = report.container.format;
    if !matches!(format, Mp4 | QuickTime | Mp3 | Wav | Aiff | Caf | Flac | Aac) {
        found.fail(say!(
            "QuickTime and iOS do not open {format} containers natively",
            format = format.name()
        ));
    }
    if let Some(video) = report.video.first() {
        if video.codec_id.as_deref() == Some("hev1") {
            found.fail(say!("HEVC uses codec tag hev1; Apple QuickTime and iOS require hvc1"));
        } else if matches!(video.codec.as_str(), "VP9" | "VP8" | "Theora") {
            found.fail(say!("QuickTime does not support {codec} video", codec = &video.codec));
        } else if video.codec == "AV1" {
            found.warn(say!("AV1 hardware decoding requires Apple M3 / A17 Pro or newer"));
        }
        if is_deep_h264(report) {
            found.fail(say!("Apple devices do not decode 10-bit H.264"));
        }
    }
    if let Some(audio) = report.audio.first() {
        let known = ["AAC", "ALAC", "AC-3", "E-AC-3", "MP3", "FLAC", "Opus"];
        if !known.contains(&audio.codec.as_str()) && !audio.codec.starts_with("PCM") {
            found.fail(say!(
                "QuickTime does not decode {codec} audio natively",
                codec = &audio.codec
            ));
        }
    }
    say!("Compatible with QuickTime, macOS and iOS")
}

fn television(report: &Report, found: &mut Findings) -> String {
    if let Some(video) = report.video.first() {
        if is_deep_h264(report) {
            found.fail(say!(
                "10-bit H.264 triggers transcoding on almost all TVs and streaming boxes"
            ));
        }
        if video.codec.contains("ProRes") || video.codec.contains("DNxHD") {
            found.fail(say!(
                "Editing codec {codec} cannot be direct-played on TVs",
                codec = &video.codec
            ));
        }
        if let Some(level) = video.level.as_ref().filter(|level| js::number(level) > 5.1) {
            found.warn(say!(
                "Codec level {level} exceeds Level 5.1 supported by many TVs",
                level = level
            ));
        }
        let vision = video.dolby_vision.as_ref();
        if vision.is_some_and(|vision| (7.0..8.0).contains(&vision.profile)) {
            found.warn(say!(
                "Dolby Vision Profile 7 (UHD Blu-ray) often falls back to HDR10 on TV apps"
            ));
        }
        if video.scan == Some(Scan::Interlaced) {
            found.warn(say!("Interlaced video may force server-side transcoding"));
        }
    }
    let is_large = |codec: &str| codec.contains("TrueHD") || codec.contains("DTS-HD");
    if let Some(audio) = report.audio.first().filter(|audio| is_large(&audio.codec)) {
        found.warn(say!(
            "{codec} requires eARC or an AVR; TV apps often transcode it",
            codec = &audio.codec
        ));
    }
    let is_picture = |format: &str| format.contains("PGS") || format.contains("VobSub");
    if report.subtitles.iter().any(|subtitle| is_picture(&subtitle.format)) {
        found.warn(say!(
            "Image-based subtitles (PGS/VobSub) can trigger video burn-in on some TVs"
        ));
    }
    say!("Ready for hardware Direct Play on modern TVs and media servers")
}

fn editing(report: &Report, found: &mut Findings) -> String {
    let format = report.container.format;
    if matches!(format, Format::Matroska | Format::WebM | Format::Flv) {
        found.warn(say!(
            "{format} is poorly supported in some NLE timelines; remuxing to MP4/MOV helps",
            format = format.name()
        ));
    }
    if let Some(video) = report.video.first() {
        if video.fps_mode == Some(FpsMode::Variable) {
            found.fail(say!(
                "Variable frame rate causes audio drift in Premiere Pro, Resolve and Final Cut"
            ));
        }
        if matches!(video.codec.as_str(), "AV1" | "VP9") {
            found.warn(say!(
                "Long-GOP {codec} scrubs slowly on editing timelines without proxies",
                codec = &video.codec
            ));
        }
        if video.scan == Some(Scan::Interlaced) {
            found.warn(say!("Interlaced footage needs a matching field order or deinterlacing"));
        }
        let rate = report
            .audio
            .first()
            .and_then(|audio| audio.sample_rate)
            .and_then(unless_zero);
        let is_usual = |rate: f64| [48_000.0, 96_000.0].iter().any(|usual| rate.total_cmp(usual).is_eq());
        if let Some(rate) = rate.filter(|rate| !is_usual(*rate)) {
            found.warn(say!(
                "Audio is {rate} kHz instead of the 48 kHz video-editing standard",
                rate = format::number(rate / 1_000.0, 1)
            ));
        }
    }
    say!("Constant frame rate and editing-friendly container and audio")
}

fn messaging(report: &Report, found: &mut Findings) -> String {
    let format = report.container.format;
    if let Some(video) = report.video.first() {
        if !matches!(format, Format::Mp4 | Format::QuickTime) {
            found.fail(say!(
                "Chat apps expect MP4 for inline video playback, not {format}",
                format = format.name()
            ));
        }
        if !video.codec.contains("H.264") {
            found.warn(say!(
                "{codec} may fail inline preview in Discord, WhatsApp or Telegram",
                codec = &video.codec
            ));
        }
        if video.bit_depth.unwrap_or(8.0) > 8.0 || unusual_chroma(report).is_some() {
            found.fail(say!(
                "Messaging apps expect 8-bit 4:2:0 video for reliable inline playback"
            ));
        }
        let is_usual = |codec: &str| matches!(codec, "AAC" | "MP3" | "Opus");
        if let Some(audio) = report.audio.first().filter(|audio| !is_usual(&audio.codec)) {
            found.warn(say!(
                "Audio codec {codec} may play without sound in chat previews",
                codec = &audio.codec
            ));
        }
    }
    if report.size > 26_214_400.0 {
        found.warn(say!(
            "File size ({size}) exceeds typical 10–25 MB chat upload limits",
            size = format::size(report.size)
        ));
    }
    say!("Plays inline reliably across chat and messaging apps")
}
