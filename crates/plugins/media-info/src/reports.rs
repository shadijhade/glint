//! Writes all that is known of media down: as the well-known `MediaInfo` does, as JSON, as a table for Excel, as Markdown, and the
//! chapters as OGM has them.

use crate::facts::{audio_of, bitrate_of, flags_of, fps_of, line_of, moment, rate_of, said, subtitles_of, video_of};
use crate::media::languages;
use crate::media::types::{
    AudioTrack, BitrateMode, Chapter, Container, Flags, FpsMode, Range, Report, Scan, SubtitleTrack, VideoTrack,
};
use crate::media::unless_zero;
use glint_plugin::{format, js};
use serde_json::{Map, Value as Json};

/// A line of a section: what it is about, and what there is to say. There is none where nothing is known.
fn line(key: &str, value: Option<String>) -> Option<String> {
    let value = value.filter(|value| !value.is_empty())?;
    let blanks = " ".repeat(24_usize.saturating_sub(js::length(key)));
    Some(format!("{key}{blanks} : {value}"))
}

fn section(title: String, lines: impl IntoIterator<Item = Option<String>>) -> String {
    let lines = std::iter::once(title).chain(lines.into_iter().flatten());
    lines.collect::<Vec<String>>().join("\n")
}

/// What a section is called, when there is more than one of its kind.
fn title(name: &str, index: usize, count: usize) -> String {
    if count > 1 {
        format!("{name} #{index}")
    } else {
        name.to_owned()
    }
}

/// A number that says something, with what it counts.
fn counted(number: Option<f64>, unit: &str) -> Option<String> {
    Some(format!("{}{unit}", js::text(number.and_then(unless_zero)?)))
}

fn written(number: Option<f64>) -> Option<String> {
    number.map(js::text)
}

/// As `MediaInfo` writes it. `has_extras` is for the chapters and tags.
#[must_use]
pub fn text(report: &Report, has_extras: bool) -> String {
    let mut sections = vec![general(report)];
    let count = report.video.len();
    sections.extend(report.video.iter().map(|video| video_section(video, report.bpp, count)));
    let count = report.audio.len();
    sections.extend(report.audio.iter().map(|audio| audio_section(audio, count)));
    let count = report.subtitles.len();
    sections.extend(
        report
            .subtitles
            .iter()
            .map(|subtitle| subtitle_section(subtitle, count)),
    );
    let mut lists: Vec<(&str, Vec<Option<String>>)> = Vec::new();
    let sidecars = report.sidecars.iter().map(|sidecar| {
        let count = sidecar.cues.and_then(unless_zero);
        let facts = [
            Some(sidecar.format.clone()),
            languages::label(sidecar.language.as_deref()),
            sidecar.is_forced.then(|| "Forced".to_owned()),
            sidecar.is_for_deaf.then(|| "SDH".to_owned()),
            count.map(|count| format!("{} cues", js::text(count))),
        ];
        line(&sidecar.place(), Some(format::facts(facts.into_iter().flatten())))
    });
    lists.push(("External Subtitles", sidecars.collect()));
    if has_extras {
        let chapters = report.chapters.iter().map(|chapter| {
            let title = chapter.title.clone();
            line(
                &moment(chapter.start),
                title.or_else(|| Some(format!("Chapter {}", chapter.index))),
            )
        });
        lists.push(("Menu / Chapters", chapters.collect()));
    }
    let attachments = report.attachments.iter().map(|file| {
        let facts = file.mime.iter().cloned().chain([format::size(file.size)]);
        line(&file.name, Some(format::facts(facts)))
    });
    lists.push(("Attachments", attachments.collect()));
    if has_extras {
        let tags = report.tags.iter().map(|tag| {
            let key = tag.scope.about(&tag.key);
            line(&key, Some(tag.value.clone()))
        });
        lists.push(("Metadata Tags", tags.collect()));
    }
    let lists = lists.into_iter().filter(|(_, lines)| !lines.is_empty());
    sections.extend(lists.map(|(title, lines)| section(title.to_owned(), lines)));
    format!("{}\n", sections.join("\n\n"))
}

/// The container with what it says more about itself: "MP4 (Base Media v2)".
#[must_use]
pub fn container_of(container: &Container) -> String {
    let name = container.format.name();
    said(container.profile.as_ref()).map_or_else(|| name.to_owned(), |profile| format!("{name} ({profile})"))
}

fn general(report: &Report) -> String {
    let container = &report.container;
    let bytes = format!(
        "{} ({} bytes)",
        format::size(report.size),
        format::number(report.size, 3)
    );
    let duration = container.duration.and_then(unless_zero);
    let is_fast = container.is_fast.map(|is_fast| {
        let answer = if is_fast {
            "Yes (moov before mdat)"
        } else {
            "No (moov at end)"
        };
        answer.to_owned()
    });
    let lines = [
        line("Complete name", Some(report.path.clone())),
        line("Format", Some(container_of(container))),
        line("Brands", container.brands.as_ref().map(|brands| brands.join(", "))),
        line("File size", Some(bytes)),
        line(
            "Duration",
            duration.map(|duration| format!("{} ({})", moment(duration), format::duration(duration, 0))),
        ),
        line("Overall bit rate", bitrate_of(container.bitrate)),
        line("Fast Start", is_fast),
        line("Title", container.title.clone()),
        line("Encoded date", container.created.and_then(js::iso)),
        line("Writing application", container.writing_app.clone()),
        line("Muxing library", container.muxing_app.clone()),
        line("Audio MD5", container.md5.clone()),
    ];
    section("General".into(), lines)
}

fn video_section(video: &VideoTrack, bpp: Option<f64>, count: usize) -> String {
    let profile = [
        ("", video.profile.as_deref()),
        ("@L", video.level.as_deref()),
        ("@", video.tier),
    ];
    let profile = profile.into_iter().filter_map(|(before, part)| {
        let part = part.filter(|part| !part.is_empty())?;
        Some(format!("{before}{part}"))
    });
    let (width, height) = (video.display_width.and_then(unless_zero), video.display_height);
    let is_other = width != Some(video.width) || height != Some(video.height);
    let shown = width.filter(|_| is_other);
    let screen = video.mastering.as_ref().and_then(|screen| {
        let brightest = js::text(screen.brightest.and_then(unless_zero)?);
        Some(format!(
            "min: {} cd/m2, max: {brightest} cd/m2",
            js::text(screen.darkest.unwrap_or(0.0))
        ))
    });
    let lines = [
        line("ID", written(video.id)),
        line("Format", Some(video.codec.clone())),
        line("Codec ID", video.codec_id.clone()),
        line("Format profile", Some(profile.collect())),
        line("HDR format", video.hdr.clone()),
        line("Width", counted(Some(video.width), " pixels")),
        line("Height", counted(Some(video.height), " pixels")),
        line(
            "Display resolution",
            shown.map(|width| format!("{} x {}", js::text(width), js::text(height.unwrap_or(0.0)))),
        ),
        line("Display aspect ratio", video.dar.clone()),
        line("Sample aspect ratio", video.sar.clone()),
        line("Rotation", counted(video.rotation, "°")),
        line("Frame rate mode", video.fps_mode.map(|mode| mode.name().to_owned())),
        line("Frame rate", fps_of(video.fps)),
        line(
            "Frame count",
            video
                .frame_count
                .and_then(unless_zero)
                .map(|count| format::number(count, 3)),
        ),
        line("Bit depth", counted(video.bit_depth, " bits")),
        line("Chroma subsampling", video.chroma.clone()),
        line("Scan type", video.scan.map(|scan| scan.name().to_owned())),
        line("Reference frames", written(video.ref_frames)),
        line("Bit rate", bitrate_of(video.bitrate)),
        line(
            "Bits/(Pixel*Frame)",
            bpp.filter(|_| video.index == 1)
                .and_then(unless_zero)
                .map(|bpp| js::fixed(bpp, 3)),
        ),
        line("Color range", video.range.map(|range| range.name().to_owned())),
        line("Color primaries", video.primaries.map(str::to_owned)),
        line("Transfer characteristics", video.transfer.map(str::to_owned)),
        line("Matrix coefficients", video.matrix.map(str::to_owned)),
        line("Mastering luminance", screen),
        line("Maximum Content Light Level", counted(video.max_cll, " cd/m2")),
        line("Maximum Frame-Average Light", counted(video.max_fall, " cd/m2")),
        line("Language", languages::label(video.language.as_deref())),
        line("Title", video.title.clone()),
        line("Flags", Some(flags_of(video.flags))),
        line("Writing library", video.encoder.clone()),
    ];
    section(title("Video", video.index, count), lines)
}

fn audio_section(audio: &AudioTrack, count: usize) -> String {
    let channels = audio.channels.and_then(unless_zero).map(js::text);
    let channels = channels.map(|count| format!("{count} ({})", audio.layout.as_ref().unwrap_or(&count)));
    let compression = audio.compression.and_then(unless_zero);
    let lines = [
        line("ID", written(audio.id)),
        line("Format", Some(audio.codec.clone())),
        line("Codec ID", audio.codec_id.clone()),
        line("Format profile", audio.profile.clone()),
        line("Spatial audio", audio.spatial.clone()),
        line("Bit rate mode", audio.bitrate_mode.map(|mode| mode.name().to_owned())),
        line("Bit rate", bitrate_of(audio.bitrate)),
        line("Channel(s)", channels),
        line("Sampling rate", rate_of(audio.sample_rate)),
        line("Bit depth", counted(audio.bit_depth, " bits")),
        line(
            "Compression ratio",
            compression.map(|part| format!("{}% of PCM", js::fixed(part * 100.0, 1))),
        ),
        line("ReplayGain track", audio.gain.clone()),
        line("ReplayGain album", audio.album_gain.clone()),
        line("Language", languages::label(audio.language.as_deref())),
        line("Title", audio.title.clone()),
        line("Flags", Some(flags_of(audio.flags))),
        line("Writing library", audio.encoder.clone()),
    ];
    section(title("Audio", audio.index, count), lines)
}

fn subtitle_section(subtitle: &SubtitleTrack, count: usize) -> String {
    let elements = subtitle.frame_count.and_then(unless_zero);
    let lines = [
        line("ID", written(subtitle.id)),
        line("Format", Some(subtitle.format.clone())),
        line("Codec ID", subtitle.codec_id.clone()),
        line("Language", languages::label(subtitle.language.as_deref())),
        line("Title", subtitle.title.clone()),
        line("Count of elements", elements.map(|count| format::number(count, 3))),
        line("Flags", Some(flags_of(subtitle.flags))),
    ];
    section(title("Text", subtitle.index, count), lines)
}

/// An object that gets one key after another. What isn't known is left out.
#[derive(Default)]
struct Object(Map<String, Json>);

impl Object {
    fn with(mut self, key: &str, value: Option<impl Into<Json>>) -> Self {
        self.0.extend(value.map(|value| (key.to_owned(), value.into())));
        self
    }

    fn text(self, key: &str, text: Option<&String>) -> Self {
        self.with(key, text.map(String::as_str))
    }

    fn number(self, key: &str, number: Option<f64>) -> Self {
        self.with(key, number.map(js::num))
    }

    fn flags(self, flags: Flags) -> Self {
        let own = Self::default()
            .with("enabled", flags.is_enabled)
            .with("default", flags.is_default)
            .with("forced", flags.is_forced)
            .with("original", flags.is_original)
            .with("commentary", flags.is_commentary)
            .with("hearingImpaired", flags.is_for_deaf)
            .with("visualImpaired", flags.is_for_blind);
        self.with("flags", Some(own.0))
    }
}

fn list<T>(all: &[T], written: impl Fn(&T) -> Object) -> Json {
    all.iter().map(|one| Json::Object(written(one).0)).collect()
}

/// As JSON. `has_extras` is for the chapters and tags.
#[must_use]
pub fn json(reports: &[&Report], has_extras: bool) -> String {
    let all: Vec<Json> = reports.iter().map(|report| json_of(report, has_extras)).collect();
    match <[Json; 1]>::try_from(all) {
        Ok([one]) => js::stringify_pretty(&one, 2),
        Err(all) => js::stringify_pretty(&Json::Array(all), 2),
    }
}

fn json_of(report: &Report, has_extras: bool) -> Json {
    let container = &report.container;
    let own = Object::default()
        .with("format", Some(container.format.name()))
        .text("profile", container.profile.as_ref())
        .with("brands", container.brands.clone())
        .number("duration", container.duration)
        .number("bitrate", container.bitrate)
        .with("fastStart", container.is_fast)
        .with("created", container.created.and_then(js::iso))
        .text("writingApp", container.writing_app.as_ref())
        .text("muxingApp", container.muxing_app.as_ref())
        .text("title", container.title.as_ref())
        .with("extensionMismatch", container.is_mismatch.then_some(true))
        .text("md5", container.md5.as_ref());
    let chapters = list(&report.chapters, |chapter| {
        Object::default()
            .with("index", Some(chapter.index))
            .number("start", Some(chapter.start))
            .number("end", chapter.end)
            .text("title", chapter.title.as_ref())
            .text("language", chapter.language.as_ref())
    });
    let tags = list(&report.tags, |tag| {
        Object::default()
            .with("scope", Some(tag.scope.name()))
            .text("key", Some(&tag.key))
            .text("value", Some(&tag.value))
    });
    let sidecars = list(&report.sidecars, |sidecar| {
        Object::default()
            .text("name", Some(&sidecar.name))
            .text("path", Some(&sidecar.path))
            .text("format", Some(&sidecar.format))
            .number("size", Some(sidecar.size))
            .text("language", sidecar.language.as_ref())
            .with("forced", sidecar.is_forced.then_some(true))
            .with("sdh", sidecar.is_for_deaf.then_some(true))
            .number("cueCount", sidecar.cues)
            .text("subfolder", sidecar.folder.as_ref())
    });
    let attachments = list(&report.attachments, |file| {
        Object::default()
            .text("name", Some(&file.name))
            .text("mimeType", file.mime.as_ref())
            .number("size", Some(file.size))
            .text("description", file.description.as_ref())
    });
    let notes = list(&report.notes, |note| {
        Object::default()
            .with("code", Some(note.code))
            .with("severity", Some(note.severity.name()))
            .text("label", Some(&note.label))
            .text("detail", Some(&note.detail))
    });
    let place = report.place.map(|place| {
        let place = Object::default()
            .number("lat", Some(place.lat))
            .number("lon", Some(place.lon))
            .number("altitude", place.altitude);
        place.0
    });
    let all = Object::default()
        .text("name", Some(&report.name))
        .text("path", Some(&report.path))
        .number("size", Some(report.size))
        .with("container", Some(own.0))
        .text("resolutionTier", report.resolution.as_ref())
        .text("audioTier", report.audio_tier.as_ref())
        .number("bpp", report.bpp.map(|bpp| js::number(&js::fixed(bpp, 4))))
        .with("video", Some(list(&report.video, video_json)))
        .with("audio", Some(list(&report.audio, audio_json)))
        .with("subtitles", Some(list(&report.subtitles, subtitle_json)))
        .with("sidecars", Some(sidecars))
        .with("attachments", Some(attachments))
        .with("chapters", has_extras.then_some(chapters))
        .with("tags", has_extras.then_some(tags))
        .with("gps", place)
        .with("health", Some(notes));
    Json::Object(all.0)
}

fn video_json(video: &VideoTrack) -> Object {
    let vision = video.dolby_vision.as_ref().map(|vision| {
        let vision = Object::default()
            .number("profile", Some(vision.profile))
            .number("level", Some(vision.level))
            .with("rpu", Some(vision.rpu))
            .with("el", Some(vision.el))
            .with("bl", Some(vision.bl))
            .number("compatId", vision.compatible)
            .text("label", Some(&vision.label));
        vision.0
    });
    let screen = video.mastering.as_ref().map(|screen| {
        let screen = Object::default()
            .number("maxLuminance", screen.brightest)
            .number("minLuminance", screen.darkest)
            .with("primaries", screen.primaries);
        screen.0
    });
    Object::default()
        .with("index", Some(video.index))
        .number("id", video.id)
        .text("codec", Some(&video.codec))
        .text("codecId", video.codec_id.as_ref())
        .text("profile", video.profile.as_ref())
        .text("level", video.level.as_ref())
        .with("tier", video.tier)
        .number("width", Some(video.width))
        .number("height", Some(video.height))
        .number("displayWidth", video.display_width)
        .number("displayHeight", video.display_height)
        .text("sar", video.sar.as_ref())
        .text("dar", video.dar.as_ref())
        .number("rotation", video.rotation)
        .number("fps", video.fps)
        .with("fpsMode", video.fps_mode.map(FpsMode::name))
        .number("frameCount", video.frame_count)
        .number("bitDepth", video.bit_depth)
        .text("chroma", video.chroma.as_ref())
        .with("scanType", video.scan.map(Scan::name))
        .with("colorPrimaries", video.primaries)
        .with("transfer", video.transfer)
        .with("matrix", video.matrix)
        .with("colorRange", video.range.map(Range::name))
        .text("hdr", video.hdr.as_ref())
        .with("dolbyVision", vision)
        .with("mastering", screen)
        .number("maxCll", video.max_cll)
        .number("maxFall", video.max_fall)
        .number("bitrate", video.bitrate)
        .number("duration", video.duration)
        .number("refFrames", video.ref_frames)
        .number("streamBytes", video.stream_bytes)
        .text("language", video.language.as_ref())
        .text("title", video.title.as_ref())
        .text("encoder", video.encoder.as_ref())
        .flags(video.flags)
}

fn audio_json(audio: &AudioTrack) -> Object {
    Object::default()
        .with("index", Some(audio.index))
        .number("id", audio.id)
        .text("codec", Some(&audio.codec))
        .text("codecId", audio.codec_id.as_ref())
        .text("profile", audio.profile.as_ref())
        .number("channels", audio.channels)
        .text("channelLayout", audio.layout.as_ref())
        .number("sampleRate", audio.sample_rate)
        .number("bitDepth", audio.bit_depth)
        .number("bitrate", audio.bitrate)
        .with("bitrateMode", audio.bitrate_mode.map(BitrateMode::name))
        .number("compressionRatio", audio.compression)
        .number("duration", audio.duration)
        .number("sampleCount", audio.sample_count)
        .number("streamBytes", audio.stream_bytes)
        .text("spatial", audio.spatial.as_ref())
        .text("language", audio.language.as_ref())
        .text("title", audio.title.as_ref())
        .text("encoder", audio.encoder.as_ref())
        .text("replayGainTrack", audio.gain.as_ref())
        .text("replayGainAlbum", audio.album_gain.as_ref())
        .flags(audio.flags)
}

fn subtitle_json(subtitle: &SubtitleTrack) -> Object {
    Object::default()
        .with("index", Some(subtitle.index))
        .number("id", subtitle.id)
        .text("format", Some(&subtitle.format))
        .text("codecId", subtitle.codec_id.as_ref())
        .text("language", subtitle.language.as_ref())
        .text("title", subtitle.title.as_ref())
        .number("frameCount", subtitle.frame_count)
        .flags(subtitle.flags)
}

/// A column of the table for Excel: what it is called, and what a file has there.
type Column = (&'static str, fn(&Report) -> Option<String>);

/// How many thousands of bits there are in a second.
fn thousands(bits: Option<f64>) -> Option<String> {
    bits.and_then(unless_zero)
        .map(|bits| js::text(js::round(bits / 1_000.0)))
}

const COLUMNS: [Column; 23] = [
    ("File", |report| Some(report.name.clone())),
    ("Container", |report| Some(report.container.format.name().into())),
    ("Size (bytes)", |report| Some(js::text(report.size))),
    ("Duration (s)", |report| Some(js::fixed(report.container.duration?, 3))),
    ("Overall Bitrate (kbps)", |report| thousands(report.container.bitrate)),
    ("Resolution", |report| {
        let video = report.video.first().filter(|video| video.width > 0.0)?;
        Some(format!("{}x{}", js::text(video.width), js::text(video.height)))
    }),
    ("Tier", |report| report.resolution.clone()),
    ("Video Codec", |report| Some(report.video.first()?.codec.clone())),
    ("Profile", |report| report.video.first()?.profile.clone()),
    ("FPS", |report| Some(js::fixed(report.video.first()?.fps?, 3))),
    ("FPS Mode", |report| Some(report.video.first()?.fps_mode?.name().into())),
    ("Bit Depth", |report| {
        let own = report.video.first().and_then(|video| video.bit_depth);
        written(own.or_else(|| report.audio.first()?.bit_depth))
    }),
    ("Chroma", |report| report.video.first()?.chroma.clone()),
    ("HDR", |report| {
        let video = report.video.first()?;
        Some(video.hdr.clone().unwrap_or_else(|| "SDR".into()))
    }),
    ("BPP", |report| Some(js::fixed(report.bpp?, 3))),
    ("Audio Codec", |report| Some(report.audio.first()?.codec.clone())),
    ("Channels", |report| {
        let audio = report.audio.first()?;
        audio.layout.clone().or_else(|| written(audio.channels))
    }),
    ("Sample Rate (Hz)", |report| written(report.audio.first()?.sample_rate)),
    ("Audio Bitrate (kbps)", |report| {
        thousands(report.audio.first()?.bitrate)
    }),
    ("Audio Tracks", |report| Some(report.audio.len().to_string())),
    ("Subtitles", |report| {
        Some((report.subtitles.len() + report.sidecars.len()).to_string())
    }),
    ("Chapters", |report| Some(report.chapters.len().to_string())),
    ("Fast Start", |report| {
        Some(if report.container.is_fast? { "Yes" } else { "No" }.into())
    }),
];

/// As a table for Excel: CSV, with a line for each file.
#[must_use]
pub fn csv(reports: &[&Report]) -> String {
    let quoted = |text: String| {
        let is_plain = !text.contains(['"', ',', '\r', '\n']);
        if is_plain {
            text
        } else {
            format!("\"{}\"", text.replace('"', "\"\""))
        }
    };
    let mut table = COLUMNS.map(|(name, _)| name).join(",");
    table.push('\n');
    let rows = reports.iter().map(|report| {
        let row = COLUMNS.map(|(_, value)| quoted(value(report).unwrap_or_default()));
        row.join(",")
    });
    table.push_str(&rows.collect::<Vec<String>>().join("\n"));
    table.push('\n');
    table
}

/// A text in a row of a table in Markdown.
#[must_use]
pub fn in_row(text: &str) -> String {
    text.replace('|', "\\|")
}

/// As Markdown: one file with all that is known of it, and many as a table.
#[must_use]
pub fn markdown(reports: &[&Report]) -> String {
    if let [report] = reports {
        let (line, all) = (line_of(report), text(report, true));
        return format!("# {}\n\n{line}\n\n```text\n{all}```\n", report.name);
    }
    let nothing = || "—".to_owned();
    let rows = reports.iter().map(|report| {
        let (video, container) = (report.video.first(), &report.container);
        let pictures = video.map(|video| {
            let bits = counted(video.bit_depth, "-bit");
            format::facts([Some(video_of(video)), bits, video.hdr.clone()].into_iter().flatten())
        });
        let size = video.filter(|video| video.width > 0.0);
        let size = size.map(|video| format!("{} × {}", js::text(video.width), js::text(video.height)));
        let duration = container.duration.and_then(unless_zero);
        let row = [
            in_row(&report.name),
            in_row(container.format.name()),
            duration.map_or_else(nothing, |duration| format::duration(duration, 0)),
            format::size(report.size),
            in_row(&pictures.unwrap_or_else(nothing)),
            size.unwrap_or_else(nothing),
            bitrate_of(container.bitrate).unwrap_or_else(nothing),
            in_row(&audio_of(&report.audio).unwrap_or_else(nothing)),
            in_row(&subtitles_of(report).unwrap_or_else(nothing)),
        ];
        format!("| {} |", row.join(" | "))
    });
    let rows: Vec<String> = rows.collect();
    format!(
        "| File | Container | Duration | Size | Video | Resolution | Bitrate | Audio | Subtitles |\n\
         | :--- | :--- | ---: | ---: | :--- | :--- | ---: | :--- | :--- |\n{}\n",
        rows.join("\n")
    )
}

/// The chapters as OGM has them, which `MKVToolNix` and others read.
#[must_use]
pub fn chapters(chapters: &[Chapter]) -> String {
    let lines = chapters.iter().zip(1..).map(|(chapter, number)| {
        let title = chapter.title.clone().unwrap_or_else(|| format!("Chapter {number}"));
        format!(
            "CHAPTER{number:0>2}={}\nCHAPTER{number:0>2}NAME={title}",
            moment(chapter.start)
        )
    });
    format!("{}\n", lines.collect::<Vec<String>>().join("\n"))
}
