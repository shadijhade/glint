//! All that one file says of itself, on four tabs. The preview shows it, and so does each page for a file that is opened there.

use super::{beginning, or_dash, saved};
use crate::compat::Target;
use crate::facts::{
    audio_of, bitrate_of, bits_of, flags_of, fps_of, line_of, moment, rate_of, said, subtitles_of, video_of,
};
use crate::media::languages;
use crate::media::notes::{HI_RES, size_of};
use crate::media::types::{AudioTrack, Format, Range, Report, Scan, Severity, VideoTrack};
use crate::media::unless_zero;
use crate::reports;
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Button, Cell, Stands, ui};
use glint_plugin::picture::Picture;
use glint_plugin::serve::Stay;
use glint_plugin::{does, format, js, say};
use std::cell::{self, RefCell};
use std::rc::Rc;

/// The number of the tab with the whole report.
const REPORT: usize = 3;

/// A name, and what there is to say of it.
type Fact = (String, Cell);

/// What the person has chosen while they look at a file.
#[derive(Default)]
pub struct One {
    /// The number of the tab that is open.
    tab: cell::Cell<usize>,
    /// Whether the report is JSON.
    is_json: cell::Cell<bool>,
    /// What was written last.
    note: RefCell<Option<String>>,
}

/// A button that puts a text on the clipboard, and says so.
fn copies(stay: &Stay, label: String, icon: &str, text: impl Fn() -> String + 'static, done: &str) -> Button {
    let (text, done): (_, Rc<str>) = (Rc::new(text), done.into());
    let copies = does!(
        [stay, text, done] || {
            stay.copy(&text()).await?;
            stay.notify(&done);
            Ok(())
        }
    );
    ui::button(label, copies).icon(icon)
}

impl One {
    /// What stands on the page of a file.
    #[must_use]
    pub fn blocks(self: &Rc<Self>, stay: &Stay, item: &Item, report: &Rc<Report>) -> Vec<Block> {
        self.with_back(stay, item, report, None)
    }

    /// The same, with a button that goes back to where the file was opened.
    #[must_use]
    pub fn with_back(
        self: &Rc<Self>,
        stay: &Stay,
        item: &Item,
        report: &Rc<Report>,
        back: Option<Button>,
    ) -> Vec<Block> {
        let tab = |label: String, icon: &str| (label, Some(icon.to_owned()));
        let tabs = vec![
            tab(say!("Overview"), "info"),
            tab(say!("Tracks"), "layers"),
            tab(say!("Chapters & Tags"), "tag"),
            tab(say!("Report"), "file-text"),
        ];
        let one = Rc::clone(self);
        let opens = does!(
            [one] | number: usize | {
                one.tab.set(number);
                Ok(())
            }
        );
        let mut blocks = vec![
            ui::tabs(self.tab.get(), tabs, opens),
            self.note.borrow().as_ref().map(|note| ui::note_in(note, "good")).into(),
        ];
        blocks.extend(match self.tab.get() {
            0 => overview(stay, report),
            1 => tracks(stay, report),
            2 => self.chapters_and_tags(stay, item, report),
            _ => self.whole(stay, item, report),
        });
        blocks.extend(back.map(Block::from));
        let own = Rc::clone(report);
        blocks.push(
            copies(
                stay,
                say!("Copy summary"),
                "copy",
                move || line_of(&own),
                &say!("Summary copied"),
            )
            .into(),
        );
        if self.tab.get() != REPORT {
            let (own, done) = (Rc::clone(report), say!("MediaInfo report copied"));
            let text = move || reports::text(&own, true);
            blocks.push(copies(stay, say!("Copy MediaInfo"), "clipboard", text, &done).into());
        }
        blocks
    }

    /// Writes `text` to a new file beside `item`, which is called like it and ends in `end`.
    async fn save(&self, item: &Item, end: &str, text: &str) -> Done {
        let place = item.beside(&format!("{}.{end}", item.stem()))?;
        let written = place.write(text.as_bytes(), false).await?;
        *self.note.borrow_mut() = Some(saved(&written.name));
        Ok(())
    }

    fn chapters_and_tags(self: &Rc<Self>, stay: &Stay, item: &Item, report: &Rc<Report>) -> Vec<Block> {
        let mut blocks = Vec::new();
        if !report.chapters.is_empty() {
            blocks.push(ui::text(format!(
                "### {}",
                say!("Chapters ({n})", n = report.chapters.len())
            )));
            let table = ui::table(report.chapters.clone())
                .id("chapters-table")
                .column_of("number", "#", |chapter| chapter.index)
                .column_of("code", say!("Start"), |chapter| moment(chapter.start))
                .column(say!("Title"), |chapter| {
                    let title = chapter.title.clone();
                    title.unwrap_or_else(|| say!("Chapter {n}", n = chapter.index))
                });
            blocks.push(table.into());
            let own = Rc::clone(report);
            let text = move || reports::chapters(&own.chapters);
            blocks.push(copies(stay, say!("Copy chapters"), "copy", text, &say!("Chapters copied")).into());
            let one = Rc::clone(self);
            let saves = does!(
                [one, item, report] || {
                    one.save(&item, "chapters.txt", &reports::chapters(&report.chapters))
                        .await
                }
            );
            blocks.push(ui::button(say!("Save chapters (.txt)"), saves).icon("download").into());
        }
        if !report.tags.is_empty() {
            blocks.push(ui::text(format!(
                "### {}",
                say!("Metadata tags ({n})", n = report.tags.len())
            )));
            let table = ui::table(report.tags.clone())
                .id("tags-table")
                .column(say!("Scope"), |tag| tag.scope.name())
                .column(say!("Tag"), |tag| tag.key.clone())
                .column(say!("Value"), |tag| tag.value.clone());
            blocks.push(table.into());
        }
        if blocks.is_empty() {
            let note = say!("This file has no embedded chapters or metadata tags");
            blocks.push(ui::note_in(note, "info"));
        }
        blocks
    }

    fn whole(self: &Rc<Self>, stay: &Stay, item: &Item, report: &Rc<Report>) -> Vec<Block> {
        let is_json = self.is_json.get();
        let text = if is_json {
            reports::json(&[report], true)
        } else {
            reports::text(report, true)
        };
        let (one, own) = (Rc::clone(self), text.clone());
        let changes = does!(
            [one] | value: String | {
                one.is_json.set(value == "json");
                Ok(())
            }
        );
        let of = vec![("text".into(), say!("MediaInfo text")), ("json".into(), "JSON".into())];
        let (kind, end) = if is_json {
            ("json", "mediainfo.json")
        } else {
            ("text", "mediainfo.txt")
        };
        let label = if is_json {
            say!("Copy JSON")
        } else {
            say!("Copy MediaInfo")
        };
        let shown = beginning(&text, 60_000);
        let text = Rc::new(text);
        let saves = does!([one, item, text] || { one.save(&item, end, &text).await });
        vec![
            ui::choice(say!("Format"), kind, of)
                .id("report-format")
                .on_text(changes)
                .into(),
            ui::code(&shown, if is_json { "json" } else { "" }),
            copies(stay, label, "copy", move || own.clone(), &say!("Report copied")).into(),
            ui::button(say!("Save report beside file"), saves)
                .icon("download")
                .into(),
        ]
    }
}

fn overview(stay: &Stay, report: &Rc<Report>) -> Vec<Block> {
    let (video, audio) = (report.video.first(), report.audio.first());
    if report.container.format == Format::Unknown && video.is_none() && audio.is_none() {
        let kind = Some(format!(".{}", report.kind)).filter(|kind| kind.len() > 1);
        return vec![
            ui::note_in(say!("No supported media headers were found in this file"), "warn"),
            ui::facts(vec![
                (say!("File size"), Cell::size(report.size)),
                (say!("Extension"), kind.into()),
            ]),
        ];
    }
    let mut blocks = Vec::new();
    let line = line_of(report);
    if !line.is_empty() {
        blocks.push(ui::text(format!("**{}**", ui::put(&line))));
    }
    let is_shown = |severity: Severity| matches!(severity, Severity::Bad | Severity::Warn);
    let notes = report.notes.iter();
    let notes = notes.filter(|note| is_shown(note.severity) || note.code == "apple-hev1");
    blocks.extend(notes.map(|note| ui::note_in(format!("{}: {}", note.label, note.detail), note.severity.name())));
    let title = if video.is_some() { say!("Video") } else { say!("Audio") };
    let stream = vec![ui::text(format!("#### {title}")), ui::facts(stream_facts(report))];
    let cover = report.cover.as_ref().map(|cover| {
        let says = cover.description.clone().unwrap_or_else(|| say!("Embedded cover art"));
        ui::picture(Picture::of_bytes(cover.bytes.clone()), says)
    });
    let mut container = vec![
        cover.into(),
        ui::text(format!("#### {}", say!("Container"))),
        ui::facts(container_facts(report)),
    ];
    let bars = bitrate_bars(report);
    if bars.len() >= 2 {
        container.extend([
            ui::text(format!("#### {}", say!("Bitrate breakdown"))),
            ui::bars(bars, None),
        ]);
    }
    container.extend(report.place.map(|place| {
        let (lat, lon) = (js::text(place.lat), js::text(place.lon));
        let address = format!("https://www.openstreetmap.org/?mlat={lat}&mlon={lon}#map=15/{lat}/{lon}");
        let opens = does!([stay, address] || { stay.open(&address).await });
        ui::button(say!("Open GPS location on map"), opens)
            .icon("compass")
            .into()
    }));
    blocks.push(ui::columns(vec![stream, container]));
    blocks.push(ui::text(format!("#### {}", say!("Playback compatibility"))));
    let verdicts: Vec<_> = Target::ALL
        .iter()
        .map(|target| (*target, target.judge(report)))
        .collect();
    let table = ui::table(verdicts)
        .id("overview-compat")
        .column(say!("Target"), |(target, _)| target.label())
        .column(say!("Status"), |(_, verdict)| verdict.status.chip())
        .column(say!("Note"), |(_, verdict)| verdict.reasons.first().cloned());
    blocks.push(table.into());
    blocks
}

fn container_facts(report: &Report) -> Vec<Fact> {
    let container = &report.container;
    let name = container.format.name();
    let profile = said(container.profile.as_ref()).filter(|profile| *profile != name);
    let format = profile.map_or_else(|| name.to_owned(), |profile| format!("{name} ({profile})"));
    let is_fast = container.is_fast.map(|is_fast| {
        if is_fast {
            Cell::chip(say!("Yes")).tone("good")
        } else {
            Cell::chip(say!("No")).tone("warn")
        }
    });
    let app = container.writing_app.as_ref().or(container.muxing_app.as_ref());
    // It stands beside the sound already.
    let sound = report.audio.first().filter(|_| report.video.is_empty());
    let app = app.filter(|app| sound.is_none_or(|sound| sound.encoder.as_ref() != Some(app)));
    vec![
        (say!("Container"), format.into()),
        (
            say!("Duration"),
            container.duration.and_then(unless_zero).map(moment).into(),
        ),
        (say!("File size"), Cell::size(report.size)),
        (say!("Overall bitrate"), bitrate_of(container.bitrate).into()),
        (say!("Fast Start"), is_fast.into()),
        (say!("Created"), container.created.map(Cell::date).into()),
        (say!("Writing app"), app.into()),
    ]
}

/// A label that says something good.
fn good(text: &str) -> Cell {
    Cell::chip(text).tone("good")
}

/// What there is to say about the first track, in short values for which there is room beside the container.
fn stream_facts(report: &Report) -> Vec<Fact> {
    let mut facts = match (report.video.first(), report.audio.first()) {
        (Some(video), _) => picture_facts(video, report),
        (None, Some(audio)) => sound_facts(audio, report),
        (None, None) => Vec::new(),
    };
    facts.extend(subtitles_of(report).map(|subtitles| (say!("Subtitles"), subtitles.into())));
    let counts = [
        (say!("Chapters"), report.chapters.len()),
        (say!("Attachments"), report.attachments.len()),
    ];
    let counts = counts.into_iter().filter(|(_, count)| *count > 0);
    facts.extend(counts.map(|(name, count)| (name, count.into())));
    facts
}

fn picture_facts(video: &VideoTrack, report: &Report) -> Vec<Fact> {
    let level = said(video.level.as_ref()).map(|level| format!("L{level}"));
    let codec = format::facts([Some(video_of(video)), level].into_iter().flatten());
    let mut facts = vec![(say!("Codec"), codec.into())];
    if video.width > 0.0 && video.height > 0.0 {
        let (width, height) = video.shown();
        let size = [Some(size_of(width, height)), video.dar.clone()];
        facts.push((say!("Resolution"), format::facts(size.into_iter().flatten()).into()));
    }
    let mode = video.fps_mode.map(|mode| mode.name().to_owned());
    let fps = format::facts([fps_of(video.fps), mode].into_iter().flatten());
    if !fps.is_empty() {
        facts.push((say!("Frame rate"), fps.into()));
    }
    let vision = video.dolby_vision.as_ref().map(|vision| vision.label.as_str());
    let hdr = vision.or_else(|| said(video.hdr.as_ref()));
    facts.extend(hdr.map(|hdr| (say!("Dynamic range"), good(hdr))));
    let color = [
        bits_of(video.bit_depth),
        video.chroma.clone(),
        hdr.is_none().then(|| "SDR".to_owned()),
        video.primaries.map(str::to_owned),
        video.scan.map(|scan| scan.name().to_owned()),
    ];
    let color = format::facts(color.into_iter().flatten());
    if !color.is_empty() {
        facts.push((say!("Color & Depth"), color.into()));
    }
    facts.extend(bitrate_of(video.bitrate).map(|bitrate| (say!("Video bitrate"), bitrate.into())));
    facts.push(match report.audio.first() {
        None => (say!("Audio"), say!("None").into()),
        Some(audio) => {
            let title = match report.audio.len() {
                1 => say!("Audio"),
                count => say!("Audio ({n})", n = count),
            };
            let sound = [
                audio_of(&report.audio),
                rate_of(audio.sample_rate),
                bits_of(audio.bit_depth),
                bitrate_of(audio.bitrate),
            ];
            (title, format::facts(sound.into_iter().flatten()).into())
        }
    });
    facts
}

fn sound_facts(audio: &AudioTrack, report: &Report) -> Vec<Fact> {
    let codec = format::facts(
        [Some(&audio.codec), audio.profile.as_ref()]
            .into_iter()
            .flatten()
            .cloned(),
    );
    let mut facts = vec![(say!("Codec"), codec.into())];
    if let Some(spatial) = said(audio.spatial.as_ref()) {
        facts.push((say!("Spatial audio"), good(spatial)));
    } else if report.audio_tier.as_deref() == Some(HI_RES) {
        facts.push((say!("Audio quality tier"), good(&say!("Hi-Res Lossless"))));
    }
    facts.extend([
        (say!("Channels"), channels_of(audio).into()),
        (say!("Sample rate"), rate_of(audio.sample_rate).into()),
        (say!("Bit depth"), bits_of(audio.bit_depth).into()),
        (say!("Bitrate"), speed_of(audio).into()),
        (say!("Compression ratio"), compression_of(audio).into()),
        (say!("Encoder"), said(audio.encoder.as_ref()).into()),
    ]);
    facts
}

fn channels_of(audio: &AudioTrack) -> Option<String> {
    audio
        .layout
        .clone()
        .or_else(|| audio.channels.and_then(unless_zero).map(js::text))
}

/// How many bits a sound has in a second, and how they are given out.
fn speed_of(audio: &AudioTrack) -> Option<String> {
    let mode = audio.bitrate_mode.map(|mode| mode.name().to_owned());
    let facts = format::facts([bitrate_of(audio.bitrate), mode].into_iter().flatten());
    (!facts.is_empty()).then_some(facts)
}

fn compression_of(audio: &AudioTrack) -> Option<String> {
    let part = audio.compression.and_then(unless_zero)?;
    Some(format!("{}%", format::number(part * 100.0, 1)))
}

/// How many bits each track has in a second, and how many are left.
fn bitrate_bars(report: &Report) -> Vec<Fact> {
    let (video, audio) = (say!("Video"), say!("Audio"));
    let pictures = report
        .video
        .iter()
        .map(|track| (&video, track.index, track.bitrate, report.video.len()));
    let sounds = report
        .audio
        .iter()
        .map(|track| (&audio, track.index, track.bitrate, report.audio.len()));
    let tracks = pictures.chain(sounds).filter_map(|(name, index, bitrate, count)| {
        let bitrate = bitrate.filter(|bitrate| *bitrate > 0.0)?;
        let name = if count > 1 {
            format!("{name} #{index}")
        } else {
            name.clone()
        };
        Some((name, js::round(bitrate / 1_000.0)))
    });
    let mut bars: Vec<(String, f64)> = tracks.collect();
    let all = report
        .container
        .bitrate
        .map_or(0.0, |bitrate| js::round(bitrate / 1_000.0));
    let known: f64 = bars.iter().map(|(_, bitrate)| bitrate).sum();
    if all > known && known > 0.0 && (all - known) / all >= 0.02 {
        bars.push((say!("Container & other"), all - known));
    }
    bars.into_iter().map(|(name, bitrate)| (name, bitrate.into())).collect()
}

/// Blocks with a head above them.
fn headed(level: &str, title: &str, facts: Vec<Fact>) -> Vec<Block> {
    vec![ui::text(format!("{level} {title}")), ui::facts(facts)]
}

fn tracks(stay: &Stay, report: &Rc<Report>) -> Vec<Block> {
    let mut blocks = Vec::new();
    if let ([video], [audio]) = (report.video.as_slice(), report.audio.as_slice()) {
        blocks.push(ui::columns(vec![
            headed("###", &say!("Video track"), video_facts(video, report)),
            headed("###", &say!("Audio tracks ({n})", n = 1), audio_facts(audio)),
        ]));
    } else {
        for video in &report.video {
            let title = match report.video.len() {
                1 => say!("Video track"),
                _ => say!("Video track #{n}", n = video.index),
            };
            blocks.extend(headed("###", &title, video_facts(video, report)));
        }
        blocks.extend(sounds(&report.audio));
    }
    blocks.extend(subtitles(stay, report));
    if !report.attachments.is_empty() {
        let title = say!("Attachments ({n})", n = report.attachments.len());
        blocks.push(ui::text(format!("### {title}")));
        let table = ui::table(report.attachments.clone())
            .id("attachments")
            .column(say!("Name"), |file| file.name.clone())
            .column(say!("Type"), |file| or_dash(file.mime.clone()))
            .column_of("size", say!("Size"), |file| file.size);
        blocks.push(table.into());
    }
    if blocks.is_empty() {
        let note = say!("No video, audio or subtitle tracks were found");
        blocks.push(ui::note_in(note, "warn"));
    }
    blocks
}

/// The tracks with sound, if it isn't one beside one with pictures.
fn sounds(all: &[AudioTrack]) -> Vec<Block> {
    if all.is_empty() {
        return Vec::new();
    }
    let title = say!("Audio tracks ({n})", n = all.len());
    let mut blocks = vec![ui::text(format!("### {title}"))];
    if all.len() > 1 {
        let table = ui::table(all.to_vec())
            .id("audio-tracks")
            .column_of("number", "#", |audio| audio.index)
            .column(say!("Codec"), |audio| match said(audio.spatial.as_ref()) {
                Some(spatial) => format!("{} ({spatial})", audio.codec),
                None => audio.codec.clone(),
            })
            .column(say!("Channels"), |audio| or_dash(channels_of(audio)))
            .column(say!("Language"), |audio| {
                or_dash(languages::label(audio.language.as_deref()))
            })
            .column(say!("Bitrate"), |audio| {
                let mode = || audio.bitrate_mode.map(|mode| mode.name().to_owned());
                or_dash(bitrate_of(audio.bitrate).or_else(mode))
            });
        blocks.push(table.into());
    }
    for audio in all {
        if all.len() > 1 {
            blocks.push(ui::text(format!("#### {}", say!("Audio track #{n}", n = audio.index))));
        }
        blocks.push(ui::facts(audio_facts(audio)));
    }
    blocks
}

/// A row of the table of subtitles.
#[derive(Clone)]
struct Subtitle {
    source: String,
    format: String,
    language: String,
    details: String,
    /// Where it is, if it is a file of its own.
    path: Option<String>,
}

fn subtitles(stay: &Stay, report: &Report) -> Vec<Block> {
    let cues = |count: Option<f64>| Some(say!("{n} cues", n = count.and_then(unless_zero)?));
    let inside = report.subtitles.iter().map(|subtitle| {
        let details = [
            subtitle.title.clone(),
            Some(flags_of(subtitle.flags)),
            cues(subtitle.frame_count),
        ];
        Subtitle {
            source: say!("Embedded"),
            format: subtitle.format.clone(),
            language: or_dash(languages::label(subtitle.language.as_deref())),
            details: format::facts(details.into_iter().flatten()),
            path: None,
        }
    });
    let beside = report.sidecars.iter().map(|sidecar| {
        let details = [
            Some(sidecar.place()),
            sidecar.is_forced.then(|| say!("Forced")),
            sidecar.is_for_deaf.then(|| say!("SDH")),
            cues(sidecar.cues),
        ];
        Subtitle {
            source: say!("External"),
            format: sidecar.format.clone(),
            language: or_dash(languages::label(sidecar.language.as_deref())),
            details: format::facts(details.into_iter().flatten()),
            path: Some(sidecar.path.clone()),
        }
    });
    let all: Vec<Subtitle> = inside.chain(beside).collect();
    if all.is_empty() {
        return Vec::new();
    }
    let title = say!("Subtitle tracks ({n})", n = all.len());
    let has_file = |subtitle: &Subtitle| subtitle.path.is_some();
    let reveals = does!([stay] | subtitle: Subtitle | {
        stay.reveal(&subtitle.path.unwrap_or_default()).await
    });
    let opens = does!([stay] | subtitle: Subtitle | {
        stay.open(&subtitle.path.unwrap_or_default()).await
    });
    let table = ui::table(all)
        .id("subtitle-tracks")
        .column(say!("Source"), |subtitle| subtitle.source.clone())
        .column(say!("Format"), |subtitle| subtitle.format.clone())
        .column(say!("Language"), |subtitle| subtitle.language.clone())
        .column(say!("Details"), |subtitle| subtitle.details.clone())
        .entry(say!("Reveal file"), Some("folder-input"), has_file, reveals)
        .entry(say!("Open file"), Some("eye"), has_file, opens)
        .stands(|subtitle| subtitle.path.as_ref().map(Stands::at));
    vec![ui::text(format!("### {title}")), table.into()]
}

fn video_facts(video: &VideoTrack, report: &Report) -> Vec<Fact> {
    let level = said(video.level.as_ref()).map(|level| format!("L{level}"));
    let tier = video.tier.map(|tier| format!("{tier} Tier"));
    let profile = [said(video.profile.as_ref()).map(str::to_owned), level, tier];
    let profile = profile.into_iter().flatten().collect::<Vec<String>>().join(" · ");
    let some = |text: String| (!text.is_empty()).then_some(text);
    let (width, height) = (
        video.display_width.and_then(unless_zero),
        video.display_height.and_then(unless_zero),
    );
    let is_other = width != Some(video.width) || height != Some(video.height);
    let shown = width.zip(height).filter(|_| is_other);
    let shape = [
        video.dar.clone(),
        said(video.sar.as_ref()).map(|sar| format!("SAR {sar}")),
    ];
    let mode = video.fps_mode.map(|mode| mode.name().to_owned());
    let bpp = report.bpp.filter(|_| video.index == 1);
    let screen = video.mastering.as_ref().and_then(|screen| {
        let brightest = format::number(screen.brightest.and_then(unless_zero)?, 3);
        Some(format!(
            "{} – {brightest} cd/m²",
            js::text(screen.darkest.unwrap_or(0.0))
        ))
    });
    let nits = |name: &str, level: Option<f64>| {
        Some(format!(
            "{name} {} nits",
            format::number(level.and_then(unless_zero)?, 3)
        ))
    };
    let light = [nits("MaxCLL", video.max_cll), nits("MaxFALL", video.max_fall)];
    vec![
        (say!("Codec"), (&video.codec).into()),
        (say!("Codec ID"), code_of(video.codec_id.as_ref())),
        (say!("Profile & Level"), some(profile).into()),
        (
            say!("Resolution"),
            (video.width > 0.0 && video.height > 0.0)
                .then(|| size_of(video.width, video.height))
                .into(),
        ),
        (
            say!("Display size"),
            shown.map(|(width, height)| size_of(width, height)).into(),
        ),
        (
            say!("Aspect ratio"),
            some(format::facts(shape.into_iter().flatten())).into(),
        ),
        (
            say!("Rotation"),
            video
                .rotation
                .and_then(unless_zero)
                .map(|by| format!("{}°", js::text(by)))
                .into(),
        ),
        (
            say!("Frame rate"),
            some(format::facts([fps_of(video.fps), mode].into_iter().flatten())).into(),
        ),
        (say!("Frame count"), video.frame_count.into()),
        (say!("Bit depth"), bits_of(video.bit_depth).into()),
        (say!("Chroma"), video.chroma.as_ref().into()),
        (say!("Scan type"), video.scan.map(Scan::name).into()),
        (say!("Reference frames"), video.ref_frames.into()),
        (say!("Bitrate"), bitrate_of(video.bitrate).into()),
        (say!("Bits/(Pixel×Frame)"), bpp.map(|bpp| format::number(bpp, 3)).into()),
        (
            say!("Dynamic range"),
            said(video.hdr.as_ref()).map_or_else(|| "SDR".into(), good),
        ),
        (say!("Color primaries"), video.primaries.into()),
        (say!("Transfer"), video.transfer.into()),
        (say!("Matrix"), video.matrix.into()),
        (say!("Color range"), video.range.map(Range::name).into()),
        (say!("Mastering display"), screen.into()),
        (
            say!("Light levels"),
            some(format::facts(light.into_iter().flatten())).into(),
        ),
        (say!("Language"), languages::label(video.language.as_deref()).into()),
        (say!("Title"), video.title.as_ref().into()),
        (say!("Flags"), some(flags_of(video.flags)).into()),
        (say!("Encoder"), video.encoder.as_ref().into()),
    ]
}

/// The sign of a codec.
fn code_of(sign: Option<&String>) -> Cell {
    said(sign).map(Cell::code).into()
}

fn audio_facts(audio: &AudioTrack) -> Vec<Fact> {
    let gain = |name: String, gain: Option<&String>| Some(format!("{name} {}", said(gain)?));
    let gains = [
        gain(say!("Track"), audio.gain.as_ref()),
        gain(say!("Album"), audio.album_gain.as_ref()),
    ];
    let some = |text: String| (!text.is_empty()).then_some(text);
    vec![
        (say!("Codec"), (&audio.codec).into()),
        (say!("Codec ID"), code_of(audio.codec_id.as_ref())),
        (say!("Profile"), audio.profile.as_ref().into()),
        (say!("Spatial audio"), said(audio.spatial.as_ref()).map(good).into()),
        (say!("Channels"), channels_of(audio).into()),
        (say!("Sample rate"), rate_of(audio.sample_rate).into()),
        (say!("Bit depth"), bits_of(audio.bit_depth).into()),
        (say!("Bitrate"), speed_of(audio).into()),
        (say!("Compression ratio"), compression_of(audio).into()),
        (
            say!("Loudness / Gain"),
            some(format::facts(gains.into_iter().flatten())).into(),
        ),
        (say!("Language"), languages::label(audio.language.as_deref()).into()),
        (say!("Title"), audio.title.as_ref().into()),
        (say!("Flags"), some(flags_of(audio.flags)).into()),
        (say!("Encoder"), audio.encoder.as_ref().into()),
    ]
}
