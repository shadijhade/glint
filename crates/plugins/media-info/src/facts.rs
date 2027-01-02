//! What is known of media in as few words as a row, a badge or a line has room for.

use crate::media::languages;
use crate::media::types::{AudioTrack, BitrateMode, Flags, Report, VideoTrack};
use crate::media::unless_zero;
use glint_plugin::{format, js, say};

/// What a text says, unless that is nothing.
#[must_use]
pub fn said(text: Option<&String>) -> Option<&str> {
    text.map(String::as_str).filter(|text| !text.is_empty())
}

/// How many bits there are in a second: "18.4 Mbit/s", "320 kbit/s".
#[must_use]
pub fn bitrate_of(bits: Option<f64>) -> Option<String> {
    let bits = bits.filter(|bits| bits.is_finite() && *bits > 0.0)?;
    Some(if bits >= 1_000_000.0 {
        let digits = if bits >= 10_000_000.0 { 1 } else { 2 };
        say!("{rate} Mbit/s", rate = format::number(bits / 1_000_000.0, digits))
    } else {
        say!("{rate} kbit/s", rate = format::number(js::round(bits / 1_000.0), 3))
    })
}

/// How many samples there are in a second: "48 kHz", "44.1 kHz".
#[must_use]
pub fn rate_of(samples: Option<f64>) -> Option<String> {
    let rate = samples.filter(|samples| *samples > 0.0)? / 1_000.0;
    let digits = usize::from(rate.fract() != 0.0);
    Some(say!("{rate} kHz", rate = format::number(rate, digits)))
}

/// How many pictures there are in a second: "23.976 fps", "29.97 fps", "60 fps".
#[must_use]
pub fn fps_of(fps: Option<f64>) -> Option<String> {
    let fps = fps.filter(|fps| fps.is_finite() && *fps > 0.0)?;
    let whole = js::round(fps);
    let (fps, digits) = if (fps - whole).abs() < 0.01 {
        (whole, 0)
    } else if (fps - 23.976).abs() < 0.01 {
        (fps, 3)
    } else {
        (fps, 2)
    };
    Some(say!("{fps} fps", fps = format::number(fps, digits)))
}

/// How many bits a color or a sample has: "10-bit".
#[must_use]
pub fn bits_of(depth: Option<f64>) -> Option<String> {
    Some(say!("{bits}-bit", bits = depth.and_then(unless_zero)?))
}

/// A moment in a film: "01:02:03.450".
#[must_use]
pub fn moment(seconds: f64) -> String {
    let seconds = if seconds.is_finite() { seconds.max(0.0) } else { 0.0 };
    let rest = js::round((seconds - seconds.floor()) * 1_000.0);
    let whole = seconds.floor() + if rest >= 1_000.0 { 1.0 } else { 0.0 };
    let (hours, minutes) = ((whole / 3_600.0).floor(), (whole % 3_600.0 / 60.0).floor());
    let [hours, minutes, seconds, rest] = [hours, minutes, whole % 60.0, rest % 1_000.0].map(js::text);
    format!("{hours:0>2}:{minutes:0>2}:{seconds:0>2}.{rest:0>3}")
}

/// What a track is for.
#[must_use]
pub fn flags_of(flags: Flags) -> String {
    let all = [
        (flags.is_default, say!("Default")),
        (flags.is_forced, say!("Forced")),
        (flags.is_original, say!("Original")),
        (flags.is_commentary, say!("Commentary")),
        (flags.is_for_deaf, say!("SDH")),
        (flags.is_for_blind, say!("Audio Description")),
    ];
    format::facts(
        all.into_iter()
            .filter(|(is_so, _)| *is_so == Some(true))
            .map(|(_, text)| text),
    )
}

/// A whole file in one line.
#[must_use]
pub fn line_of(report: &Report) -> String {
    let (video, audio) = (report.video.first(), report.audio.first());
    let mut facts: Vec<Option<String>> = Vec::new();
    if let Some(video) = video {
        facts.extend([
            report.resolution.clone(),
            Some(video_of(video)),
            bits_of(video.bit_depth.filter(|bits| *bits > 8.0)),
            video.hdr.clone(),
            fps_of(video.fps),
        ]);
    } else if let Some(audio) = audio {
        facts.extend([
            Some(audio.codec.clone()),
            audio.spatial.clone(),
            bits_of(audio.bit_depth),
            rate_of(audio.sample_rate),
            audio.layout.clone(),
        ]);
    } else {
        facts.push(Some(report.container.format.name().to_owned()));
    }
    let duration = report.container.duration.and_then(unless_zero);
    facts.extend([
        bitrate_of(report.container.bitrate),
        duration.map(|duration| format::duration(duration, 0)),
    ]);
    if let Some(audio) = audio.filter(|_| video.is_some()) {
        facts.push(Some(match report.audio.len() {
            1 => format::facts(
                [Some(&audio.codec), audio.layout.as_ref()]
                    .into_iter()
                    .flatten()
                    .cloned(),
            ),
            count => say!("{n} audio tracks", n = count),
        }));
    }
    let subtitles = report.subtitles.len() + report.sidecars.len();
    facts.extend((subtitles > 0).then(|| Some(say!("{n} subtitles", n = subtitles))));
    format::facts(facts.into_iter().flatten())
}

/// How pictures are written: "HEVC Main 10".
#[must_use]
pub fn video_of(video: &VideoTrack) -> String {
    let codec = match video.codec.as_str() {
        codec if codec.contains("HEVC") => "HEVC",
        codec if codec.contains("H.264") => "H.264",
        codec => codec,
    };
    said(video.profile.as_ref()).map_or_else(|| codec.to_owned(), |profile| format!("{codec} {profile}"))
}

/// The first sound, and how many more there are: "E-AC-3 Atmos, 5.1 (+2)".
#[must_use]
pub fn audio_of(tracks: &[AudioTrack]) -> Option<String> {
    let first = tracks.first()?;
    let codec = if said(first.spatial.as_ref()).is_some() {
        format!("{} Atmos", first.codec)
    } else {
        first.codec.clone()
    };
    let layout = first.layout.as_ref();
    let layout = layout.map(|layout| layout.replacen(" (2.0)", "", 1).replacen(" (1.0)", "", 1));
    let is_lossless = tracks.len() == 1 && first.bitrate_mode == Some(BitrateMode::Lossless);
    let rate = rate_of(first.sample_rate.filter(|_| is_lossless));
    let facts = format::facts([Some(codec), layout, rate].into_iter().flatten());
    Some(match tracks.len() {
        1 => facts,
        count => format!("{facts} (+{})", count - 1),
    })
}

/// The languages of the subtitles, and how many there are: "EN, AR, DE (7)".
#[must_use]
pub fn subtitles_of(report: &Report) -> Option<String> {
    let inside = report.subtitles.iter().map(|subtitle| &subtitle.language);
    let beside = report.sidecars.iter().map(|sidecar| &sidecar.language);
    let (mut count, mut languages) = (0, Vec::new());
    for language in inside.chain(beside) {
        count += 1;
        languages.extend(languages::short(language.as_deref()).filter(|language| !languages.contains(language)));
    }
    languages.truncate(3);
    let languages = languages.join(", ");
    match count {
        0 => None,
        count if languages.is_empty() => Some(count.to_string()),
        1 => Some(languages),
        count => Some(format!("{languages} ({count})")),
    }
}
