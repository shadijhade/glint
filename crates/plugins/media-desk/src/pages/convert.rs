//! "Convert…": other types of files for videos and sounds.

use super::batch::{Failures, Job, Outcome, open_clips, write};
use super::fields::quality_field;
use crate::clip::{Clip, Kind};
use crate::containers::{fits, streams_for};
use crate::encoders::{Quality, with_encoder};
use crate::ffmpeg::Tell;
use crate::making::convert::{Target, converted, hindrance_of, moving_gif, needed_codec};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Cell as Value, Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, js, say, store};
use serde_json::{Value as Json, json};
use std::cell::Cell;
use std::rc::Rc;

/// What is kept for the next time.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Settings {
    target: Target,
    quality: Quality,
    /// How wide a GIF is, and how many pictures it has in a second.
    width: f64,
    frames_per_second: f64,
}

const USUAL: Settings = Settings {
    target: Target::MP4,
    quality: Quality::High,
    width: 480.0,
    frames_per_second: 15.0,
};

impl Settings {
    /// What is kept as `key`, or `usual` where nothing is.
    async fn kept(key: &str, usual: Self) -> Done<Self> {
        let kept = store::get(key).await?;
        let text = |key: &str| kept.get(key).and_then(Json::as_str);
        let number = |key: &str| kept.get(key).and_then(Json::as_f64);
        Ok(Self {
            target: text("target").and_then(Target::by).unwrap_or(usual.target),
            quality: text("quality").and_then(Quality::by).unwrap_or(usual.quality),
            width: number("width").unwrap_or(usual.width),
            frames_per_second: number("framesPerSecond").unwrap_or(usual.frames_per_second),
        })
    }

    fn written(&self) -> Json {
        json!({
            "target": self.target.name(),
            "quality": self.quality.name(),
            "width": js::num(self.width),
            "framesPerSecond": js::num(self.frames_per_second),
        })
    }
}

/// A GIF with more pictures than this is larger than most places take.
const MANY_PICTURES: f64 = 450.0;

/// What the page has.
struct Converting {
    stay: Stay,
    clips: Vec<Rc<Clip>>,
    failures: Failures,
    /// Where the settings are kept. Those for sounds alone are others than those for videos.
    key: &'static str,
    settings: Cell<Settings>,
    outcome: Outcome,
}

/// Converts the files that the person chose.
pub async fn convert(stay: Stay) -> Done<Option<View>> {
    let (clips, failures) = open_clips(&stay).await?;
    let (key, usual) = if clips.iter().any(|clip| clip.video().is_some()) {
        ("convert", USUAL)
    } else {
        let target = Target::MP3;
        ("convert sounds", Settings { target, ..USUAL })
    };
    let page = Rc::new(Converting {
        stay,
        clips,
        failures,
        key,
        settings: Cell::new(Settings::kept(key, usual).await?),
        outcome: Outcome::default(),
    });
    Ok(ui::view(move || page.view()))
}

impl Converting {
    /// Changes the settings.
    #[expect(clippy::unnecessary_wraps, reason = "it is all that the change of a field comes to")]
    fn set(&self, change: impl FnOnce(&mut Settings)) -> Done {
        let mut settings = self.settings.get();
        change(&mut settings);
        self.settings.set(settings);
        Ok(())
    }

    fn view(self: &Rc<Self>) -> Leaf {
        let me = Rc::clone(self);
        let Settings { target, quality, .. } = self.settings.get();
        let count = self
            .clips
            .iter()
            .filter(|clip| hindrance_of(clip, target).is_none())
            .count();
        let title = match &*self.clips {
            [clip] => say!("Convert “{name}”", name = &clip.file.name),
            clips => say!("Convert {n} files", n = clips.len()),
        };
        let into = does!([me] | target: Target | { me.set(|settings| settings.target = target) });
        let like = does!([me] | quality: Quality | { me.set(|settings| settings.quality = quality) });
        ui::page(
            title,
            vec![
                ui::choices(say!("Into"), &target, self.targets())
                    .id("target")
                    .on_change(into)
                    .into(),
                if target.container().is_none() {
                    self.gif_fields()
                } else {
                    quality_field(quality, like).into()
                },
                self.fates_table(),
                self.failures.shown(),
                self.outcome.shown(),
                ui::button(say!("Convert"), does!([me] || { me.convert_all().await }))
                    .main()
                    .off(count == 0)
                    .into(),
            ],
        )
    }

    fn targets(&self) -> Vec<(Target, String)> {
        let pictures = [
            say!("MP4, plays everywhere"),
            say!("WebM, for web pages"),
            say!("MKV, takes all that is in a video"),
            say!("MOV, for Apple's programs"),
            say!("GIF, a picture that moves"),
        ];
        let sounds = [
            say!("MP3, plays everywhere"),
            say!("M4A, smaller than MP3"),
            say!("Opus, the smallest"),
            say!("FLAC, without loss"),
            say!("WAV, without loss and large"),
        ];
        let has_video = self.clips.iter().any(|clip| clip.video().is_some());
        let pictures = Target::PICTURES.into_iter().zip(pictures).filter(|_| has_video);
        pictures.chain(Target::SOUNDS.into_iter().zip(sounds)).collect()
    }

    fn gif_fields(self: &Rc<Self>) -> Block {
        let me = Rc::clone(self);
        let Settings {
            width,
            frames_per_second,
            ..
        } = self.settings.get();
        let lengths = self
            .clips
            .iter()
            .filter(|clip| clip.video().is_some())
            .map(|clip| clip.seconds);
        let pictures = js::round(lengths.fold(0.0, f64::max) * frames_per_second);
        let as_wide = does!(
            [me] | width: Option<f64> | { me.set(|settings| settings.width = width.unwrap_or(USUAL.width)) }
        );
        let as_often = does!(
            [me] | rate: Option<f64> | {
                me.set(|settings| settings.frames_per_second = rate.unwrap_or(USUAL.frames_per_second))
            }
        );
        let note = (pictures > MANY_PICTURES).then(|| {
            ui::note_in(
                say!(
                    "That is a GIF of {n} pictures, which is very large. Cut the video first, if only a part of it matters",
                    n = pictures
                ),
                "warn",
            )
        });
        vec![
            ui::columns(vec![
                vec![
                    ui::number(say!("Width"), Some(width))
                        .id("width")
                        .min(16.0)
                        .max(3_840.0)
                        .more("unit", "px")
                        .on_amount(as_wide)
                        .into(),
                ],
                vec![
                    ui::number(say!("Pictures a second"), Some(frames_per_second))
                        .id("framesPerSecond")
                        .min(1.0)
                        .max(50.0)
                        .on_amount(as_often)
                        .into(),
                ],
            ]),
            note.into(),
        ]
        .into()
    }

    /// What becomes of each file.
    fn fates_table(&self) -> Block {
        let target = self.settings.get().target;
        let fate = |clip: &Clip, kind| match hindrance_of(clip, target) {
            Some(_) => Value::default(),
            None => fate_of(clip, kind, target),
        };
        ui::table(self.clips.clone())
            .column_if_any(say!("File"), |clip| Value::from(&clip.file))
            .column_if_any(say!("Length"), |clip| Value::duration(clip.seconds))
            .column_if_any(say!("Picture"), |clip| fate(clip, Kind::Video))
            .column_if_any(say!("Sound"), |clip| fate(clip, Kind::Audio))
            .column_if_any(say!("Subtitles"), |clip| fate(clip, Kind::Subtitle))
            .column_if_any(say!("Left alone"), |clip| hindrance_of(clip, target))
            .into()
    }

    async fn convert_all(self: &Rc<Self>) -> Done {
        let settings = self.settings.get();
        store::set(self.key, &settings.written()).await?;
        let wanted = self
            .clips
            .iter()
            .filter(|clip| hindrance_of(clip, settings.target).is_none());
        let jobs = wanted.map(|clip| {
            let own = Rc::clone(clip);
            Job {
                of: clip.file.clone(),
                seconds: length_of(clip, settings.target),
                work: Box::new(move |tell| Box::pin(async move { convert_one(&own, settings, tell).await })),
            }
        });
        self.outcome
            .does(jobs.collect(), &self.stay, settings.written())
            .await?;
        self.outcome.close_when_done(&self.stay);
        Ok(())
    }
}

/// What becomes of all streams of a kind that are in a clip.
fn fate_of(clip: &Clip, kind: Kind, target: Target) -> Value {
    if !clip.has(kind) {
        return Value::default();
    }
    let left_out = || Value::chip(say!("Left out")).tone("warn");
    let converted = || Value::chip(say!("Converted")).tone("info");
    let Some(to) = target.container() else {
        // A GIF has nothing but pictures, which are always made anew.
        return if kind == Kind::Video { converted() } else { left_out() };
    };
    let mut taken = streams_for(clip, to);
    taken.retain(|stream| stream.kind() == kind);
    if taken.is_empty() {
        left_out()
    } else if taken.into_iter().all(|stream| fits(stream, to)) {
        Value::chip(say!("Copied")).tone("good")
    } else {
        converted()
    }
}

/// How long a new file should become. A video's sound can end before its picture does, or the other way round.
fn length_of(clip: &Clip, target: Target) -> f64 {
    let Some(video) = clip.video() else { return clip.seconds };
    let own = match target.container() {
        Some(to) if to.picture.is_some() => None,
        Some(_) => clip.sounds().next().and_then(|sound| sound.of.seconds),
        None => video.of.seconds,
    };
    own.unwrap_or(clip.seconds)
}

async fn convert_one(clip: &Rc<Clip>, settings: Settings, tell: Tell) -> Done<Item> {
    let Settings {
        target,
        quality,
        width,
        frames_per_second,
    } = settings;
    let writes = |command, tell| write(&clip.file, clip.file.stem(), target.name(), command, tell);
    let Some(to) = target.container() else {
        let gif = moving_gif(clip, width, frames_per_second);
        return writes(gif.ok_or_else(|| Fault::broken("A GIF needs a picture"))?, tell).await;
    };
    match needed_codec(clip, to) {
        Some(codec) => {
            let work = |encoder| writes(converted(clip, to, quality, Some(encoder)), Rc::clone(&tell));
            with_encoder(codec, true, work).await
        }
        None => writes(converted(clip, to, quality, None), tell).await,
    }
}
