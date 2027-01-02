//! A badge beside each video and sound of a folder that somebody opened, with the most telling thing about it, and how much of
//! them there is above the files.

use crate::columns::is_to_be_read;
use crate::facts::{audio_of, bitrate_of, bits_of, fps_of, said, subtitles_of, video_of};
use crate::media::inspect::inspect;
use crate::media::notes::{HI_RES, LOSSLESS, short_resolution_of, size_of};
use crate::media::types::{Format, FpsMode, Note, Report, Scan, Severity, Wanted};
use crate::media::unless_zero;
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::serve::Mark;
use glint_plugin::{format, js, say};

/// How many files are looked at in a folder, so that a large one takes no longer.
const MOST: usize = 60;

/// How many lines a tip has room for.
const MOST_LINES: usize = 10;

/// What is known of the files of a folder together.
#[derive(Default)]
struct Sum {
    duration: f64,
    videos: usize,
    sounds: usize,
    bright: usize,
    fine: usize,
    doubtful: usize,
}

/// What stands beside the files of a `folder`, by their names.
pub async fn marks(folder: Item) -> Done<Vec<(String, Mark)>> {
    let all = folder.list().await?;
    let files: Vec<&Item> = all.iter().filter(|entry| is_to_be_read(entry)).collect();
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let (mut marks, mut sum) = (Vec::new(), Sum::default());
    for file in files.iter().take(MOST) {
        glint_plugin::now::check()?;
        let wanted = Wanted {
            is_quick: true,
            ..Wanted::default()
        };
        // One that can't be read has no badge.
        let Ok(report) = inspect(file, wanted).await else {
            continue;
        };
        if report.container.format == Format::Unknown {
            continue;
        }
        sum.add(&report);
        if let Some((text, tone)) = badge_of(&report) {
            marks.push((file.name.clone(), Mark::new(text).tone(tone).tip(tip_of(&report))));
        }
    }
    marks.push((".".into(), sum.mark(files.len())));
    Ok(marks)
}

/// Those notes that something is in the way.
fn warnings(report: &Report) -> impl Iterator<Item = &Note> {
    let notes = report.notes.iter();
    notes.filter(|note| matches!(note.severity, Severity::Bad | Severity::Warn))
}

impl Sum {
    fn add(&mut self, report: &Report) {
        self.duration += report.container.duration.unwrap_or(0.0);
        let (video, audio) = (report.video.first(), report.audio.first());
        if video.is_some() {
            self.videos += 1;
        } else if audio.is_some() {
            self.sounds += 1;
        }
        self.bright += usize::from(video.is_some_and(|video| video.hdr.is_some()));
        let is_fine = report.audio_tier.as_deref() == Some(HI_RES);
        self.fine += usize::from(is_fine || audio.is_some_and(|audio| audio.spatial.is_some()));
        self.doubtful += usize::from(warnings(report).next().is_some());
    }

    /// What stands above the files, of which there are `count`.
    fn mark(&self, count: usize) -> Mark {
        let duration = (self.duration > 0.0).then(|| format::duration(self.duration, 0));
        let facts = [
            Some(say!("{n} media", n = count)),
            duration.clone(),
            (self.bright > 0).then(|| say!("{n} HDR", n = self.bright)),
            (self.fine > 0 && self.bright == 0).then(|| say!("{n} Hi-Res", n = self.fine)),
        ];
        let lines = [
            (self.videos > 0).then(|| say!("{n} videos", n = self.videos)),
            (self.sounds > 0).then(|| say!("{n} audio files", n = self.sounds)),
            duration.map(|duration| format!("{}: {duration}", say!("Total duration"))),
            (self.bright > 0).then(|| say!("{n} HDR / Dolby Vision", n = self.bright)),
            (self.doubtful > 0).then(|| say!("{n} with warnings", n = self.doubtful)),
            (count > MOST).then(|| say!("Showing badges for the first {n} media files", n = MOST)),
        ];
        let lines: Vec<String> = lines.into_iter().flatten().collect();
        let tone = match (self.doubtful, self.bright + self.fine) {
            (0, 0) => "info",
            (0, _) => "good",
            _ => "warn",
        };
        Mark::new(format::facts(facts.into_iter().flatten()))
            .tone(tone)
            .tip(lines.join("\n"))
    }
}

/// The most telling thing about a file in a few letters, and its tone.
fn badge_of(report: &Report) -> Option<(String, &'static str)> {
    let (video, audio) = (report.video.first(), report.audio.first());
    if report.container.is_mismatch {
        return Some((say!("Mismatch"), "bad"));
    }
    if let Some(video) = video {
        if let Some(vision) = &video.dolby_vision {
            let other = vision.compatible.and_then(unless_zero);
            let other = other.filter(|_| (8.0..9.0).contains(&vision.profile));
            let other = other.map(|other| format!(".{}", js::text(other))).unwrap_or_default();
            return Some((format!("DV {}{other}", js::text(vision.profile)), "good"));
        }
        if let Some(hdr) = said(video.hdr.as_ref()) {
            return Some((hdr.to_owned(), "good"));
        }
        if video.fps_mode == Some(FpsMode::Variable) {
            return Some(("VFR".into(), "warn"));
        }
        if video.scan == Some(Scan::Interlaced) {
            return Some((say!("Interlaced"), "warn"));
        }
        if video.width > 0.0 {
            let (width, height) = video.shown();
            let size = short_resolution_of(width, height);
            if let Some(bits) = video.bit_depth.filter(|bits| *bits >= 10.0) {
                return Some((format!("{size} {}b", js::text(bits)), "good"));
            }
            let codec = ["HEVC", "ProRes"].into_iter().find(|own| video.codec.contains(own));
            let codec = codec.or_else(|| (video.codec == "AV1").then_some("AV1"));
            let codec = codec.filter(|_| !matches!(size.as_str(), "8K" | "5K" | "4K"));
            return Some((codec.map_or(size, str::to_owned), "info"));
        }
    }
    let audio = audio?;
    if let Some(spatial) = &audio.spatial {
        let name = if spatial.contains("Atmos") { "Atmos" } else { "DTS:X" };
        return Some((name.into(), "good"));
    }
    match report.audio_tier.as_deref() {
        Some(HI_RES) => Some(("Hi-Res".into(), "good")),
        Some(LOSSLESS) => Some((audio.codec.clone(), "info")),
        _ => {
            let bitrate = js::round(audio.bitrate.and_then(unless_zero)? / 1_000.0);
            Some((format!("{}k", js::text(bitrate)), "info"))
        }
    }
}

/// What a person sees while the mouse rests on a file's badge.
fn tip_of(report: &Report) -> String {
    let container = &report.container;
    let duration = container.duration.and_then(unless_zero);
    let first = [
        Some(container.format.name().to_owned()),
        duration.map(|duration| format::duration(duration, 0)),
        bitrate_of(container.bitrate),
    ];
    let mut lines = vec![format::facts(first.into_iter().flatten())];
    if let Some(video) = report.video.first() {
        let (width, height) = video.shown();
        let facts = [
            Some(video_of(video)),
            (video.width > 0.0).then(|| size_of(width, height)),
            fps_of(video.fps),
            bits_of(video.bit_depth),
            video.chroma.clone(),
            video.hdr.clone(),
        ];
        lines.push(format!(
            "{}: {}",
            say!("Video"),
            format::facts(facts.into_iter().flatten())
        ));
    }
    lines.extend(audio_of(&report.audio).map(|audio| format!("{}: {audio}", say!("Audio"))));
    lines.extend(subtitles_of(report).map(|subtitles| format!("{}: {subtitles}", say!("Subtitles"))));
    lines.extend(warnings(report).map(|note| format!("! {}: {}", note.label, note.detail)));
    lines.truncate(MOST_LINES);
    lines.join("\n")
}
