//! How good the pictures and the sound of a file are in a word, and what there is to say about it.

use super::types::{AudioTrack, BitrateMode, Format, FpsMode, Note, Report, Scan, Severity};
use super::unless_zero;
use crate::facts::{bits_of, rate_of};
use glint_plugin::{format, js, say};

/// What a file of this type is, if it is what its type says.
fn expected(kind: &str) -> &'static [Format] {
    match kind {
        "mp4" | "m4v" | "m4a" | "m4b" | "3gp" | "3g2" => &[Format::Mp4],
        "f4v" => &[Format::Mp4, Format::Flv],
        "mov" => &[Format::QuickTime, Format::Mp4],
        "mkv" | "mka" => &[Format::Matroska],
        "webm" => &[Format::WebM, Format::Matroska],
        "avi" => &[Format::Avi],
        "wav" => &[Format::Wav],
        "aif" | "aiff" => &[Format::Aiff],
        "mp3" => &[Format::Mp3],
        "flac" => &[Format::Flac],
        "ogg" | "oga" | "ogv" | "opus" => &[Format::Ogg],
        "wmv" | "wma" | "asf" => &[Format::Asf],
        "flv" => &[Format::Flv],
        "mts" | "m2ts" => &[Format::MpegTs],
        "aac" => &[Format::Aac, Format::Mp4],
        "caf" => &[Format::Caf],
        _ => &[],
    }
}

/// Adds to a report what follows from all that the file says.
pub fn add(report: &mut Report) {
    let (format, expected) = (report.container.format, expected(&report.kind));
    report.container.is_mismatch = format != Format::Unknown && !expected.is_empty() && !expected.contains(&format);
    if let Some(video) = report
        .video
        .first()
        .filter(|video| video.width > 0.0 && video.height > 0.0)
    {
        let (wide, high) = video.shown();
        report.resolution = Some(resolution_of(wide, high));
        let bitrate = video.bitrate.or_else(|| rest_of(report)).and_then(unless_zero);
        let fps = video.fps.filter(|fps| *fps > 0.0);
        report.bpp = bitrate
            .zip(fps)
            .map(|(bitrate, fps)| bitrate / (video.width * video.height * fps));
    }
    report.audio_tier = report.audio.first().map(tier_of);
    report.notes = notes_of(report);
}

/// What is left of the bits in a second for the pictures, once the sound has its own.
fn rest_of(report: &Report) -> Option<f64> {
    let all = report.container.bitrate.and_then(unless_zero)?;
    let sound: f64 = report.audio.iter().filter_map(|audio| audio.bitrate).sum();
    Some(if all - sound > 0.0 { all - sound } else { all })
}

/// How large pictures are, in a word. A part of a screen that somebody has filmed has no such word.
#[must_use]
pub fn resolution_of(width: f64, height: f64) -> String {
    let (long, short) = (js::larger(width, height), js::smaller(width, height));
    let word = if long >= 7_680.0 || short >= 4_320.0 {
        "8K UHD"
    } else if long >= 5_120.0 || short >= 2_880.0 {
        "5K"
    } else if long >= 3_840.0 || short >= 2_160.0 {
        "4K UHD"
    } else if long >= 2_560.0 || short >= 1_440.0 {
        "1440p QHD"
    } else if long >= 1_920.0 || short >= 1_080.0 {
        "1080p FHD"
    } else if short > 768.0 {
        return size_of(width, height);
    } else if long >= 1_280.0 || short >= 720.0 {
        "720p HD"
    } else if short >= 576.0 {
        "576p SD"
    } else if short >= 480.0 {
        "480p SD"
    } else if short >= 360.0 {
        "360p"
    } else {
        return size_of(width, height);
    };
    word.to_owned()
}

/// "1920 × 1080".
#[must_use]
pub fn size_of(width: f64, height: f64) -> String {
    format!("{} × {}", js::text(width), js::text(height))
}

/// The same in as few letters as a badge and a name have room for: "4K", "1080p".
#[must_use]
pub fn short_resolution_of(width: f64, height: f64) -> String {
    let (long, short) = (js::larger(width, height), js::smaller(width, height));
    let word = if long >= 7_680.0 || short >= 4_320.0 {
        "8K"
    } else if long >= 5_120.0 || short >= 2_880.0 {
        "5K"
    } else if long >= 3_840.0 || short >= 2_160.0 {
        "4K"
    } else if long >= 2_560.0 || short >= 1_440.0 {
        "1440p"
    } else if long >= 1_920.0 || short >= 1_080.0 {
        "1080p"
    } else if short > 768.0 {
        return format!("{}p", js::text(short));
    } else if long >= 1_280.0 || short >= 720.0 {
        "720p"
    } else if short >= 576.0 {
        "576p"
    } else if short >= 480.0 {
        "480p"
    } else if short >= 360.0 {
        "360p"
    } else {
        return format!("{}p", js::text(short));
    };
    word.to_owned()
}

/// What sound better than that of a CD is called.
pub const HI_RES: &str = "Hi-Res Lossless";

/// What sound is called that has lost nothing.
pub const LOSSLESS: &str = "Lossless";

/// How good the sound is, in a word.
fn tier_of(audio: &AudioTrack) -> String {
    if let Some(spatial) = &audio.spatial {
        return spatial.clone();
    }
    let is_fine = audio.bit_depth.unwrap_or(0.0) >= 24.0 || audio.sample_rate.unwrap_or(0.0) > 48_000.0;
    let word = match audio.bitrate_mode {
        Some(BitrateMode::Lossless) if is_fine => HI_RES,
        Some(BitrateMode::Lossless) => LOSSLESS,
        _ if audio.bitrate.unwrap_or(0.0) >= 256_000.0 => "High Bitrate",
        _ => "Standard",
    };
    word.to_owned()
}

/// The notes of a file, one after another.
#[derive(Default)]
struct Notes(Vec<Note>);

impl Notes {
    fn add(&mut self, code: &'static str, severity: Severity, label: String, detail: String) {
        self.0.push(Note {
            code,
            severity,
            label,
            detail,
        });
    }
}

fn notes_of(report: &Report) -> Vec<Note> {
    let (mut notes, container) = (Notes::default(), &report.container);
    if container.is_mismatch {
        let detail = say!(
            "Its extension is .{ext}, but its bytes are {format}",
            ext = &report.kind,
            format = container.format.name()
        );
        notes.add("extension-mismatch", Severity::Bad, say!("Container mismatch"), detail);
    }
    about_brightness(report, &mut notes);
    about_sound(report, &mut notes);
    match container.is_fast {
        Some(true) => {
            let detail = say!("The moov header comes before media data, so streaming begins at once");
            notes.add("fast-start", Severity::Good, say!("Fast Start"), detail);
        }
        Some(false) => {
            let detail = say!("The moov header sits at the end of the file, which slows web playback");
            notes.add("moov-at-end", Severity::Warn, say!("No Fast Start"), detail);
        }
        None => {}
    }
    about_pictures(report, &mut notes);
    if let Some(place) = report.place {
        let detail = say!(
            "This file stores recording coordinates ({lat}, {lon})",
            lat = js::fixed(place.lat, 4),
            lon = js::fixed(place.lon, 4)
        );
        notes.add("gps-location", Severity::Warn, say!("Embedded GPS location"), detail);
    }
    if !report.sidecars.is_empty() {
        let label = say!("{n} external subtitles", n = report.sidecars.len());
        let detail = say!("Matching subtitle files were found next to this video");
        notes.add("external-subtitles", Severity::Info, label, detail);
    }
    notes.0
}

/// Dolby Vision, or else HDR.
fn about_brightness(report: &Report, notes: &mut Notes) {
    let Some(video) = report.video.first() else { return };
    if let Some(vision) = &video.dolby_vision {
        let detail = say!("Dynamic HDR metadata detected (Level {level})", level = vision.level);
        notes.add("dolby-vision", Severity::Good, vision.label.clone(), detail);
    } else if let Some(hdr) = &video.hdr {
        let detail = match video.max_cll.and_then(unless_zero) {
            Some(most) => say!(
                "High dynamic range video (MaxCLL {cll} nits)",
                cll = format::number(most, 3)
            ),
            None => say!("High dynamic range video"),
        };
        notes.add("hdr", Severity::Good, hdr.clone(), detail);
    }
}

/// How good the sound is, if that is worth a word.
fn about_sound(report: &Report, notes: &mut Notes) {
    let Some(audio) = report.audio.first() else { return };
    let tier = report.audio_tier.as_deref();
    if let Some(spatial) = &audio.spatial {
        let detail = say!("Object-based spatial audio track");
        notes.add("spatial-audio", Severity::Good, spatial.clone(), detail);
    } else if tier == Some(HI_RES) {
        let facts = [bits_of(audio.bit_depth), rate_of(audio.sample_rate)];
        let detail = format::facts(facts.into_iter().flatten());
        notes.add("hires-audio", Severity::Good, say!("Hi-Res Lossless"), detail);
    } else if tier == Some(LOSSLESS) && report.video.is_empty() {
        let detail = say!("No lossy compression");
        notes.add("lossless-audio", Severity::Info, say!("Lossless audio"), detail);
    }
}

/// What can be in the way of whoever plays or cuts the pictures.
fn about_pictures(report: &Report, notes: &mut Notes) {
    let Some(video) = report.video.first() else { return };
    if video.fps_mode == Some(FpsMode::Variable) {
        let detail = say!("Frame timings vary across the clip; video editors can drift out of sync");
        notes.add("vfr", Severity::Warn, say!("Variable frame rate"), detail);
    }
    if video.scan == Some(Scan::Interlaced) {
        let detail = say!("Interlaced fields require deinterlacing on progressive displays");
        notes.add("interlaced", Severity::Warn, say!("Interlaced video"), detail);
    }
    if report.audio.is_empty() {
        let detail = say!("This video file contains no audio streams");
        notes.add("no-audio", Severity::Info, say!("No audio track"), detail);
    }
    let is_mp4 = matches!(report.container.format, Format::Mp4 | Format::QuickTime);
    if video.codec_id.as_deref() == Some("hev1") && is_mp4 {
        let detail = say!("Apple QuickTime and iOS expect the hvc1 codec tag for HEVC playback");
        notes.add("apple-hev1", Severity::Info, say!("HEVC tag hev1"), detail);
    }
    if video.codec.contains("H.264") && video.bit_depth.unwrap_or(8.0) >= 10.0 {
        let detail = say!("Most TVs, phones and hardware decoders do not support 10-bit H.264");
        notes.add("hi10p", Severity::Warn, say!("H.264 10-bit (Hi10P)"), detail);
    }
}
