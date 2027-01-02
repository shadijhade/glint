//! Files side by side: what each is, row by row, and whether they differ in it.

use crate::facts::{audio_of, bitrate_of, bits_of, fps_of, rate_of, said, subtitles_of, video_of};
use crate::media::notes::size_of;
use crate::media::types::{Range, Report, VideoTrack};
use crate::media::unless_zero;
use crate::reports::{container_of, in_row};
use glint_plugin::{format, js, say};
use std::rc::Rc;

/// What files have or are, one beside the other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// What it belongs to: the pictures, the sound.
    pub group: String,
    /// What it is.
    pub metric: String,
    /// What each file has there.
    pub values: Vec<String>,
}

impl Row {
    /// Whether not all have the same.
    #[must_use]
    pub fn differs(&self) -> bool {
        self.values.windows(2).any(|pair| pair[0] != pair[1])
    }
}

/// The rows of a comparison, one after another.
struct Rows<'a> {
    reports: &'a [Rc<Report>],
    group: String,
    all: Vec<Row>,
}

impl Rows<'_> {
    /// Adds a row, unless no file has anything there.
    fn add(&mut self, metric: String, value: impl Fn(&Report) -> Option<String>) {
        let values: Vec<Option<String>> = self.reports.iter().map(|report| value(report)).collect();
        if values.iter().any(Option::is_some) {
            let values = values.into_iter().map(|value| value.unwrap_or_else(|| "—".into()));
            self.all.push(Row {
                group: self.group.clone(),
                metric,
                values: values.collect(),
            });
        }
    }

    /// The same for the pictures.
    fn add_video(&mut self, metric: String, value: impl Fn(&VideoTrack) -> Option<String>) {
        self.add(metric, |report| value(report.video.first()?));
    }
}

/// Puts files side by side.
#[must_use]
pub fn compare(reports: &[Rc<Report>]) -> Vec<Row> {
    let mut rows = Rows {
        reports,
        group: say!("General"),
        all: Vec::new(),
    };
    general(&mut rows);
    if reports.iter().any(|report| !report.video.is_empty()) {
        rows.group = say!("Video");
        pictures(&mut rows);
    }
    if reports.iter().any(|report| !report.audio.is_empty()) {
        rows.group = say!("Audio");
        sound(&mut rows);
    }
    rows.group = say!("Subtitles & Extras");
    rows.add(say!("Subtitles"), subtitles_of);
    let counted = |count: usize| (count > 0).then(|| count.to_string());
    rows.add(say!("Chapters"), |report| counted(report.chapters.len()));
    rows.add(say!("Attachments"), |report| counted(report.attachments.len()));
    rows.all
}

fn general(rows: &mut Rows<'_>) {
    let sizes = rows.reports.iter().map(|report| report.size).filter(|size| *size > 0.0);
    let smallest = sizes.reduce(f64::min);
    rows.add(say!("Container"), |report| Some(container_of(&report.container)));
    rows.add(say!("File size"), |report| {
        let size = format::size(report.size);
        let more = smallest.filter(|smallest| report.size > *smallest);
        let more = more.map_or(0.0, |smallest| js::round((report.size - smallest) / smallest * 100.0));
        Some(if more > 0.0 {
            format!("{size} (+{}%)", js::text(more))
        } else {
            size
        })
    });
    rows.add(say!("Duration"), |report| {
        let duration = report.container.duration.and_then(unless_zero)?;
        Some(format::duration(duration, 1))
    });
    rows.add(say!("Overall bitrate"), |report| bitrate_of(report.container.bitrate));
    rows.add(say!("Fast Start"), |report| {
        let is_fast = report.container.is_fast?;
        Some(if is_fast { say!("Yes") } else { say!("No") })
    });
    rows.add(say!("Writing app"), |report| {
        let app = report.container.writing_app.as_ref();
        app.or(report.container.muxing_app.as_ref()).cloned()
    });
}

fn pictures(rows: &mut Rows<'_>) {
    rows.add_video(say!("Video codec"), |video| Some(video_of(video)));
    rows.add_video(say!("Codec ID"), |video| video.codec_id.clone());
    rows.add_video(say!("Level"), |video| {
        let level = said(video.level.as_ref())?;
        Some(match video.tier {
            Some(tier) => format!("L{level} ({tier})"),
            None => format!("L{level}"),
        })
    });
    rows.add_video(say!("Resolution"), |video| {
        (video.width > 0.0).then(|| size_of(video.width, video.height))
    });
    rows.add(say!("Resolution tier"), |report| report.resolution.clone());
    rows.add_video(say!("Aspect ratio"), |video| video.dar.clone());
    rows.add_video(say!("Frame rate"), |video| {
        video.fps.and_then(unless_zero)?;
        let mode = video.fps_mode.map(|mode| mode.name().to_owned());
        Some(format::facts([fps_of(video.fps), mode].into_iter().flatten()))
    });
    rows.add_video(say!("Bit depth"), |video| bits_of(video.bit_depth));
    rows.add_video(say!("Chroma"), |video| video.chroma.clone());
    rows.add_video(say!("Dynamic range"), |video| {
        Some(video.hdr.clone().unwrap_or_else(|| "SDR".into()))
    });
    rows.add_video(say!("Color space"), |video| {
        let range = video.range.map(Range::name);
        let facts = format::facts([video.primaries, video.transfer, range].into_iter().flatten());
        (!facts.is_empty()).then_some(facts)
    });
    rows.add_video(say!("Scan type"), |video| Some(video.scan?.name().to_owned()));
    rows.add_video(say!("Video bitrate"), |video| bitrate_of(video.bitrate));
    rows.add(say!("Bits/(Pixel×Frame)"), |report| {
        Some(format::number(report.bpp?, 3))
    });
}

fn sound(rows: &mut Rows<'_>) {
    rows.add(say!("Audio tracks"), |report| {
        let count = report.audio.len();
        (count > 0).then(|| count.to_string())
    });
    rows.add(say!("Primary audio"), |report| audio_of(&report.audio));
    rows.add(say!("Audio bitrate"), |report| {
        bitrate_of(report.audio.first()?.bitrate)
    });
    rows.add(say!("Sample rate"), |report| rate_of(report.audio.first()?.sample_rate));
    rows.add(say!("Audio bit depth"), |report| {
        bits_of(report.audio.first()?.bit_depth)
    });
    rows.add(say!("Spatial audio"), |report| {
        report.audio.iter().find_map(|audio| audio.spatial.clone())
    });
}

/// A comparison as a table in Markdown.
#[must_use]
pub fn markdown(reports: &[Rc<Report>], rows: &[Row]) -> String {
    let names: Vec<String> = reports.iter().map(|report| in_row(&report.name)).collect();
    let lines = vec![":---"; reports.len()];
    let rows = rows.iter().map(|row| {
        let values: Vec<String> = row.values.iter().map(|value| in_row(value)).collect();
        let status = if row.differs() { "Differs" } else { "Same" };
        format!("| **{}** | {} | {status} |", in_row(&row.metric), values.join(" | "))
    });
    format!(
        "# Media Comparison\n\n| Metric | {} | Status |\n| :--- | {} | :---: |\n{}\n",
        names.join(" | "),
        lines.join(" | "),
        rows.collect::<Vec<String>>().join("\n")
    )
}
