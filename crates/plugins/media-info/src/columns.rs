//! The ten columns. Those of one list look at each file once, whatever of them are shown.

use crate::facts::{audio_of, bits_of, subtitles_of, video_of};
use crate::media::inspect::inspect;
use crate::media::notes::size_of;
use crate::media::types::{BitrateMode, Format, Report, VideoTrack, Wanted, is_media};
use crate::media::unless_zero;
use glint_plugin::files::Item;
use glint_plugin::js;
use glint_plugin::now::{self, Together};
use glint_plugin::page::Cell;
use glint_plugin::run::Shared;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// What is known of a file, if it can be read.
type Seen = Option<Rc<Report>>;

/// What is known of the files of a list, by their paths.
struct Sheet {
    of: Together,
    files: HashMap<String, Shared<Seen>>,
}

/// What is known of the files of each list that Glint asks for now.
#[derive(Default)]
pub struct Known(RefCell<Vec<Sheet>>);

impl Known {
    /// What is known of an item, which is looked at only the first time that its list asks for it.
    pub async fn of(&self, item: &Item) -> Seen {
        if !is_to_be_read(item) {
            return None;
        }
        let Some(of) = now::together() else {
            return look(item.clone()).await;
        };
        self.seen_for(of, item).await
    }

    fn seen_for(&self, of: Together, item: &Item) -> impl Future<Output = Seen> + use<> {
        let mut sheets = self.0.borrow_mut();
        sheets.retain(|sheet| sheet.of.goes_on());
        let begin = || Shared::begin(look(item.clone()));
        if let Some(sheet) = sheets.iter_mut().find(|sheet| sheet.of == of) {
            return sheet.files.entry(item.path.clone()).or_insert_with(begin).seen();
        }
        let file = begin();
        let seen = file.seen();
        let files = HashMap::from([(item.path.clone(), file)]);
        sheets.push(Sheet { of, files });
        seen
    }
}

/// Whether a file is one that says something about itself. Those that are only online aren't fetched for a column.
#[must_use]
pub fn is_to_be_read(item: &Item) -> bool {
    !item.is_folder && !item.is_online && item.size > 0.0 && is_media(&item.kind())
}

async fn look(item: Item) -> Seen {
    let wanted = Wanted {
        is_quick: true,
        ..Wanted::default()
    };
    inspect(&item, wanted).await.ok().map(Rc::new)
}

/// What a column says of a file.
pub type Column = fn(&Report) -> Option<Cell>;

/// The columns, by what `plugin.json` calls them.
pub const COLUMNS: [(&str, Column); 10] = [
    ("codec", codec),
    ("resolution", |report| {
        let video = report
            .video
            .first()
            .filter(|video| video.width > 0.0 && video.height > 0.0)?;
        let (width, height) = video.shown();
        Some(size_of(width, height).into())
    }),
    ("bitrate", |report| {
        let own = [
            report.container.bitrate,
            report.video.first().and_then(|video| video.bitrate),
            report.audio.first().and_then(|audio| audio.bitrate),
        ];
        let bitrate = own.into_iter().flatten().next().filter(|bitrate| *bitrate > 0.0)?;
        Some(js::round(bitrate / 1_000.0).into())
    }),
    ("fps", |report| {
        let fps = report.video.first()?.fps.filter(|fps| fps.is_finite() && *fps > 0.0)?;
        Some((js::round(fps * 1_000.0) / 1_000.0).into())
    }),
    ("bitDepth", |report| {
        let own = report.video.first().and_then(|video| video.bit_depth);
        let bits = own.or_else(|| report.audio.first()?.bit_depth);
        bits_of(bits).map(Cell::from)
    }),
    ("dynamicRange", |report| {
        let video: &VideoTrack = report.video.first()?;
        Some(video.hdr.as_deref().unwrap_or("SDR").into())
    }),
    ("audio", |report| audio_of(&report.audio).map(Cell::from)),
    ("subtitles", |report| subtitles_of(report).map(Cell::from)),
    ("duration", |report| {
        let duration = report.container.duration.filter(|duration| *duration > 0.0)?;
        Some(Cell::duration(duration))
    }),
    ("container", |report| {
        let format = report.container.format;
        (format != Format::Unknown).then(|| format.name().into())
    }),
];

fn codec(report: &Report) -> Option<Cell> {
    if let Some(video) = report.video.first() {
        return Some(video_of(video).into());
    }
    let audio = report.audio.first()?;
    let bits = audio.bit_depth.and_then(unless_zero);
    let codec = match (audio.bitrate_mode, bits) {
        (Some(BitrateMode::Lossless), Some(bits)) => format!("{} {}-bit", audio.codec, js::text(bits)),
        (Some(mode), _) if mode != BitrateMode::Lossless => format!("{} {}", audio.codec, mode.name()),
        _ => audio.codec.clone(),
    };
    Some(codec.into())
}
