//! A badge beside each video and sound of a folder that somebody opened, with the most telling thing about it, and how much of
//! them there is above the files.
//!
//! On a hard disk it takes a while to look at hundreds of them. So Glint gets the badges in parts where it asks for the rest
//! ([`glint_plugin::serve::MORE`]), and what was seen of a file is kept until the file is another.

use crate::columns::is_to_be_read;
use crate::facts::{audio_of, bitrate_of, bits_of, fps_of, said, subtitles_of, video_of};
use crate::media::inspect::inspect;
use crate::media::notes::{HI_RES, LOSSLESS, short_resolution_of, size_of};
use crate::media::types::{Format, FpsMode, Note, Report, Scan, Severity, Wanted};
use crate::media::unless_zero;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::serve::{MORE, Mark};
use glint_plugin::{format, js, now, run, say};
use std::cell::RefCell;
use std::collections::HashMap;

/// How many files are looked at in a folder at most.
const MOST: usize = 5_000;

/// How long files are looked at before Glint gets the badges that there are by then, in milliseconds.
const A_PART: f64 = 1_500.0;

/// How long in all for a Glint that doesn't ask for the rest. It shows none before the answer, and gives up after thirty
/// seconds.
const AT_ONCE: f64 = 10_000.0;

/// Of how many folders it is kept what was seen there: as many as somebody has side by side.
const KEPT: usize = 4;

/// How many lines a tip has room for.
const MOST_LINES: usize = 10;

/// What a file says of itself, as far as the badges go.
#[expect(clippy::struct_excessive_bools, reason = "each is counted for itself")]
struct Facts {
    badge: Option<Mark>,
    duration: f64,
    has_video: bool,
    has_sound: bool,
    bright: bool,
    fine: bool,
    doubtful: bool,
}

/// What was seen of a file that had this size and was last changed then. Nothing where it can't be read.
struct Seen {
    size: f64,
    modified: f64,
    facts: Option<Facts>,
}

/// What was seen of the files in one folder, by their names.
type Folder = HashMap<String, Seen>;

/// A folder's path, and the language that its badges are in.
type Key = (String, String);

thread_local! {
    /// The folders that were looked at last, the newest at the end.
    static SEEN: RefCell<Vec<(Key, Folder)>> = const { RefCell::new(Vec::new()) };
}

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

/// What stands beside the files of a `folder`, by their names: of as many as there was time for, and with [`MORE`] where Glint
/// `asks_again` for the others.
pub async fn marks(folder: Item, asks_again: bool) -> Done<Vec<(String, Mark)>> {
    marks_within(folder, asks_again, if asks_again { A_PART } else { AT_ONCE }).await
}

/// [`marks`], looking at files for `most` milliseconds.
pub(crate) async fn marks_within(folder: Item, asks_again: bool, most: f64) -> Done<Vec<(String, Mark)>> {
    let all = folder.list().await?;
    let files: Vec<&Item> = all.iter().filter(|entry| is_to_be_read(entry)).collect();
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let key = (folder.path.clone(), now::app().language.clone());
    let kept = SEEN.with_borrow_mut(|all| {
        let at = all.iter().position(|(own, _)| *own == key)?;
        Some(all.remove(at).1)
    });
    let mut seen = kept.unwrap_or_default();
    let looked = look(&files, &mut seen, most).await;
    let (mut marks, mut sum, mut known) = (Vec::new(), Sum::default(), 0);
    for file in files.iter().take(MOST) {
        let Some(seen) = seen.get(&file.name).filter(|seen| seen.is_of(file)) else {
            continue;
        };
        known += 1;
        let Some(facts) = &seen.facts else { continue };
        sum.add(facts);
        marks.extend(facts.badge.clone().map(|badge| (file.name.clone(), badge)));
    }
    let is_through = matches!(looked, Ok(true));
    if is_through {
        // One that couldn't be read can be the next time.
        seen.retain(|_, seen| seen.facts.is_some());
    }
    SEEN.with_borrow_mut(|all| {
        all.push((key, seen));
        if all.len() > KEPT {
            all.remove(0);
        }
    });
    looked?;
    marks.push((".".into(), sum.mark(files.len(), known)));
    if asks_again && !is_through {
        marks.push((MORE.into(), Mark::new("…")));
    }
    Ok(marks)
}

/// Looks at those of `files` that it hasn't `seen` as they are now, for `most` milliseconds, and at one of them in any case: it
/// would never be through otherwise. Says whether it is.
async fn look(files: &[&Item], seen: &mut Folder, most: f64) -> Done<bool> {
    let (began, mut has_looked) = (run::now(), false);
    for file in files.iter().take(MOST) {
        if seen.get(&file.name).is_some_and(|seen| seen.is_of(file)) {
            continue;
        }
        if has_looked && run::now() - began >= most {
            return Ok(false);
        }
        now::check()?;
        has_looked = true;
        let wanted = Wanted {
            is_quick: true,
            ..Wanted::default()
        };
        // One that can't be read has no badge.
        let facts = match inspect(file, wanted).await {
            Err(Fault::Stopped) => return Err(Fault::Stopped),
            Ok(report) if report.container.format != Format::Unknown => Some(Facts::of(&report)),
            _ => None,
        };
        let (size, modified) = (file.size, file.modified);
        seen.insert(file.name.clone(), Seen { size, modified, facts });
    }
    Ok(true)
}

impl Seen {
    /// Whether `file` is still as it was then.
    fn is_of(&self, file: &Item) -> bool {
        self.size.to_bits() == file.size.to_bits() && self.modified.to_bits() == file.modified.to_bits()
    }
}

impl Facts {
    fn of(report: &Report) -> Self {
        let (video, audio) = (report.video.first(), report.audio.first());
        let is_fine = report.audio_tier.as_deref() == Some(HI_RES);
        let badge = badge_of(report).map(|(text, tone)| Mark::new(text).tone(tone).tip(tip_of(report)));
        Self {
            badge,
            duration: report.container.duration.unwrap_or(0.0),
            has_video: video.is_some(),
            has_sound: audio.is_some(),
            bright: video.is_some_and(|video| video.hdr.is_some()),
            fine: is_fine || audio.is_some_and(|audio| audio.spatial.is_some()),
            doubtful: warnings(report).next().is_some(),
        }
    }
}

/// Those notes that something is in the way.
fn warnings(report: &Report) -> impl Iterator<Item = &Note> {
    let notes = report.notes.iter();
    notes.filter(|note| matches!(note.severity, Severity::Bad | Severity::Warn))
}

impl Sum {
    fn add(&mut self, facts: &Facts) {
        self.duration += facts.duration;
        self.videos += usize::from(facts.has_video);
        self.sounds += usize::from(facts.has_sound && !facts.has_video);
        self.bright += usize::from(facts.bright);
        self.fine += usize::from(facts.fine);
        self.doubtful += usize::from(facts.doubtful);
    }

    /// What stands above the files, of which there are `count`, and this many `known`.
    fn mark(&self, count: usize, known: usize) -> Mark {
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
            (count > known).then(|| say!("Showing badges for the first {n} media files", n = known)),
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
