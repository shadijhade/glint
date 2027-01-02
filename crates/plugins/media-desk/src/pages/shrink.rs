//! "Make smaller…": videos below a size, as mail and chats want them, or of a quality.

use super::batch::{Failures, Job, Outcome, open_clips};
use super::fields::quality_field;
use crate::clip::{Clip, Kind, Video};
use crate::containers::{MKV, MP4};
use crate::encoders::{Codec, Quality, encoders_for, is_of_card, with_encoder};
use crate::ffmpeg::{BROKEN, Tell, reason_of};
use crate::filters::side_of;
use crate::making::shrink::{
    Looks, SIDES, Share, Smaller, bare, estimate, make_below, make_smaller, of_quality, share_of, shrunk,
};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Item, Writes};
use glint_plugin::page::{Block, Cell as Value, Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, js, say, store};
use serde_json::{Value as Json, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// What is kept for the next time.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Settings {
    /// Whether they get below a size. Otherwise they get a quality.
    by_size: bool,
    megabytes: f64,
    quality: Quality,
    codec: Codec,
    /// The longest that the short side of a picture may be. With 0, that is left to the size, or it stays as it is.
    side: f64,
    uses_card: bool,
}

const KEY: &str = "shrink";

/// The size to stay below, unless the person says another.
const USUAL_SIZE: f64 = 10.0;

/// A megabyte as mail and chats count it is this or more.
const MEGABYTE: f64 = 1_000_000.0;

impl Settings {
    async fn kept() -> Done<Self> {
        let kept = store::get(KEY).await?;
        let text = |key: &str| kept.get(key).and_then(Json::as_str);
        let number = |key: &str, usual| kept.get(key).and_then(Json::as_f64).unwrap_or(usual);
        Ok(Self {
            by_size: text("by") != Some("quality"),
            megabytes: number("megabytes", USUAL_SIZE),
            quality: text("quality").and_then(Quality::by).unwrap_or(Quality::Good),
            codec: text("codec").and_then(Codec::by).unwrap_or(Codec::H264),
            side: number("side", 0.0),
            uses_card: kept.get("usesCard").and_then(Json::as_bool).unwrap_or(true),
        })
    }

    fn written(&self) -> Json {
        json!({
            "by": if self.by_size { "size" } else { "quality" },
            "megabytes": js::num(self.megabytes),
            "quality": self.quality.name(),
            "codec": self.codec.name(),
            "side": js::num(self.side),
            "usesCard": self.uses_card,
        })
    }
}

/// A video that is to become smaller.
#[derive(Clone)]
struct Shrinking {
    clip: Rc<Clip>,
    video: Video,
}

/// What becomes of a video: its share of the size, or why nothing is made of it.
#[derive(Clone)]
struct Row {
    of: Shrinking,
    share: Option<Share>,
    hindrance: Option<String>,
}

/// What the page has.
struct Page {
    stay: Stay,
    videos: Vec<Shrinking>,
    failures: RefCell<Failures>,
    settings: Cell<Settings>,
    /// Whether a graphics card can encode with the chosen codec.
    has_card: Cell<bool>,
    /// About how many bytes files come to with these settings, by their paths.
    estimates: RefCell<HashMap<String, f64>>,
    outcome: Outcome,
}

/// Makes the videos smaller that the person chose.
pub async fn shrink(stay: Stay) -> Done<Option<View>> {
    let (clips, mut failures) = open_clips(&stay).await?;
    let mut videos = Vec::new();
    for clip in clips {
        match clip.video().cloned() {
            Some(video) => videos.push(Shrinking { clip, video }),
            None => failures.set(&clip.file, say!("There is no picture in it")),
        }
    }
    if videos.is_empty() {
        return Err(Fault::said(say!("There is no picture in it")));
    }
    let page = Rc::new(Page {
        settings: Cell::new(Settings::kept().await?),
        stay,
        videos,
        failures: RefCell::new(failures),
        has_card: Cell::new(false),
        estimates: RefCell::default(),
        outcome: Outcome::default(),
    });
    let text = say!("Tries what this PC can encode with");
    page.stay.progress(None, Some(&text)).await?;
    page.set(|_| {}).await?;
    Ok(ui::view(move || page.view()))
}

impl Page {
    /// Changes the settings. What was estimated before doesn't stand any more, nor why something couldn't be.
    async fn set(&self, change: impl FnOnce(&mut Settings)) -> Done {
        let mut settings = self.settings.get();
        change(&mut settings);
        self.settings.set(settings);
        self.estimates.borrow_mut().clear();
        for video in &self.videos {
            self.failures.borrow_mut().remove(&video.clip.file);
        }
        let encoders = encoders_for(settings.codec).await?;
        self.has_card.set(encoders.into_iter().any(is_of_card));
        Ok(())
    }

    fn view(self: &Rc<Self>) -> Leaf {
        let me = Rc::clone(self);
        let (settings, rows) = (self.settings.get(), self.rows());
        let title = match &*self.videos {
            [video] => say!("Make “{name}” smaller", name = &video.clip.file.name),
            videos => say!("Make {n} videos smaller", n = videos.len()),
        };
        let with_card = self.has_card.get().then(|| {
            ui::switch(say!("With the graphics card"), settings.uses_card)
                .id("usesCard")
                .more(
                    "hint",
                    say!("Much faster. Without it, a picture looks a little better at the same size"),
                )
                .on_switch(does!(
                    [me] | uses_card: bool | { me.set(|settings| settings.uses_card = uses_card).await }
                ))
        });
        let is_less = rows.iter().any(|row| row.share.is_some() && loses_more(&row.of.clip));
        let less = is_less.then(|| {
            ui::note_in(
                say!("Below a size, only the picture and the first sound come along"),
                "warn",
            )
        });
        let estimate =
            (!settings.by_size).then(|| ui::button(say!("Estimate"), does!([me] || { me.estimate_all().await })));
        let is_off = rows.iter().all(|row| row.hindrance.is_some());
        ui::page(
            title,
            vec![
                self.aim_fields(),
                self.codec_field(),
                self.side_field(),
                with_card.into(),
                less.into(),
                self.table(rows),
                self.comparison(),
                self.failures.borrow().shown(),
                self.outcome.shown(),
                estimate.into(),
                ui::button(say!("Make smaller"), does!([me] || { me.shrink_all().await }))
                    .main()
                    .off(is_off)
                    .into(),
            ],
        )
    }

    /// The fields for how small the videos are to become.
    fn aim_fields(self: &Rc<Self>) -> Block {
        let me = Rc::clone(self);
        let Settings {
            by_size,
            megabytes,
            quality,
            ..
        } = self.settings.get();
        let of = vec![
            ("size".to_owned(), say!("Below a size")),
            ("quality".to_owned(), say!("By quality")),
        ];
        let by = ui::choice(say!("How"), if by_size { "size" } else { "quality" }, of)
            .id("by")
            .on_text(does!(
                [me] | by: String | { me.set(|settings| settings.by_size = by == "size").await }
            ));
        let most = if by_size {
            ui::number(say!("Below"), Some(megabytes))
                .id("megabytes")
                .min(1.0)
                .more("unit", say!("MB"))
                .more("hint", say!("Many chats take 10 MB, and most mail takes 20 MB"))
                .on_amount(does!(
                    [me] | most: Option<f64> | {
                        me.set(|settings| settings.megabytes = most.unwrap_or(USUAL_SIZE)).await
                    }
                ))
        } else {
            quality_field(
                quality,
                does!([me] | quality: Quality | { me.set(|settings| settings.quality = quality).await }),
            )
        };
        vec![by.into(), most.into()].into()
    }

    fn codec_field(self: &Rc<Self>) -> Block {
        let me = Rc::clone(self);
        let of = [
            (Codec::H264, say!("H.264, plays everywhere")),
            (Codec::Hevc, say!("H.265, smaller")),
            (Codec::Av1, say!("AV1, the smallest")),
        ];
        ui::choices(say!("Codec"), &self.settings.get().codec, of)
            .id("codec")
            .on_change(does!(
                [me] | codec: Codec | { me.set(|settings| settings.codec = codec).await }
            ))
            .into()
    }

    fn side_field(self: &Rc<Self>) -> Block {
        let (me, largest) = (Rc::clone(self), self.largest_side());
        let as_it_is = if self.settings.get().by_size {
            say!("As fits the size")
        } else {
            say!("As large as it is")
        };
        let smaller = SIDES.into_iter().filter(|side| *side < largest);
        let of = [(0.0, as_it_is)]
            .into_iter()
            .chain(smaller.map(|side| (side, format!("{side}p"))));
        ui::choices(say!("Picture"), &self.side(), of)
            .id("side")
            .on_change(does!(
                [me] | side: f64 | { me.set(|settings| settings.side = side).await }
            ))
            .into()
    }

    fn largest_side(&self) -> f64 {
        let sides = self.videos.iter().map(|video| side_of(&video.video));
        sides.fold(f64::NEG_INFINITY, f64::max)
    }

    /// The chosen side. One that was chosen for larger videos than these are is none.
    fn side(&self) -> f64 {
        let side = self.settings.get().side;
        if side < self.largest_side() { side } else { 0.0 }
    }

    fn rows(&self) -> Vec<Row> {
        let settings = self.settings.get();
        let (limit, side) = (settings.megabytes * MEGABYTE, self.side());
        let rows = self.videos.iter().map(|of| {
            let row = |share, hindrance| Row {
                of: of.clone(),
                share,
                hindrance,
            };
            if !settings.by_size {
                return row(None, None);
            }
            if of.clip.file.size <= limit {
                return row(None, Some(say!("It is small enough")));
            }
            // Nobody can tell then how much each second of it can have.
            if of.clip.seconds <= 0.0 {
                return row(None, Some(say!(BROKEN)));
            }
            match share_of(&of.clip, &of.video, limit, settings.codec, side) {
                Some(share) => row(Some(share), None),
                None => row(None, Some(say!("It is too long for this size"))),
            }
        });
        rows.collect()
    }

    fn table(&self, rows: Vec<Row>) -> Block {
        let (estimates, made) = (self.estimates.borrow(), self.outcome.made());
        let after = |row: &Row| {
            let made = made.iter().rev().find(|made| made.of.path == row.of.clip.file.path);
            made.map(|made| Value::size(made.file.size))
        };
        ui::table(rows)
            .column_if_any(say!("File"), |row| Value::from(&row.of.clip.file))
            .column_if_any(say!("Length"), |row| Value::duration(row.of.clip.seconds))
            .column_if_any(say!("Now"), |row| Value::size(row.of.clip.file.size))
            .column_if_any(say!("Picture"), |row| {
                row.share.map(|share| format!("{}p", js::text(share.side)))
            })
            .column_if_any(say!("Will look"), |row| row.share.map(|share| looks_chip(share.looks)))
            .column_if_any(say!("About"), |row| {
                estimates.get(&row.of.clip.file.path).map(|bytes| Value::size(*bytes))
            })
            .column_if_any(say!("After"), after)
            .column_if_any(say!("Left alone"), |row| row.hindrance.clone())
            .into()
    }

    /// The picture in the middle of a video, before and after.
    fn comparison(&self) -> Block {
        let made = self.outcome.made();
        let ([made, ..], [video]) = (&*made, &*self.videos) else {
            return Block::Nothing;
        };
        let middle = video.clip.seconds / 2.0;
        let seen = |file: &Item| file.picture().moment(middle).fit(1_280.0, 1_280.0);
        ui::compare(seen(&made.of), seen(&made.file), say!("Before and after"))
    }

    async fn estimate_all(&self) -> Done {
        let settings = self.settings.get();
        let Settings {
            quality,
            codec,
            side,
            uses_card,
            ..
        } = settings;
        for (number, video) in self.videos.iter().enumerate() {
            let (clip, file) = (&video.clip, &video.clip.file);
            let count = |count: usize| u32::try_from(count).map_or(0.0, f64::from);
            let far = (count(number), count(self.videos.len()));
            self.stay.progress(Some(far), Some(&file.name)).await?;
            self.failures.borrow_mut().remove(file);
            let smaller = of_quality(quality, side, &MP4);
            let bytes = with_encoder(codec, uses_card, |encoder| estimate(clip, encoder, &smaller)).await;
            match bytes {
                Ok(bytes) => {
                    self.estimates.borrow_mut().insert(file.path.clone(), bytes);
                }
                Err(fault) => {
                    let why = reason_of(fault)?;
                    self.failures.borrow_mut().set(file, why);
                }
            }
        }
        Ok(())
    }

    async fn shrink_all(&self) -> Done {
        let settings = self.settings.get();
        store::set(KEY, &settings.written()).await?;
        let rows = self.rows().into_iter().filter(|row| row.hindrance.is_none());
        let jobs = rows.map(
            |Row {
                 of: Shrinking { clip, .. },
                 share,
                 ..
             }| Job {
                of: clip.file.clone(),
                seconds: clip.seconds,
                work: Box::new(move |tell| {
                    Box::pin(async move {
                        match share {
                            Some(share) => shrink_below(&clip, share, settings, tell).await,
                            None => shrink_to(&clip, settings, tell).await,
                        }
                    })
                }),
            },
        );
        self.outcome.does(jobs.collect(), &self.stay, settings.written()).await
    }
}

/// Whether a video has more in it than what a file below a size gets.
fn loses_more(clip: &Clip) -> bool {
    clip.sounds().count() > 1 || clip.has(Kind::Subtitle)
}

fn looks_chip(looks: Looks) -> Value {
    match looks {
        Looks::Good => Value::chip(say!("Good")).tone("good"),
        Looks::Soft => Value::chip(say!("Softer")).tone("info"),
        Looks::Poor => Value::chip(say!("Poor")).tone("warn"),
    }
}

/// Makes a video that stays below a size. Nothing but its picture and its first sound are in it.
async fn shrink_below(clip: &Clip, share: Share, settings: Settings, tell: Tell) -> Done<Item> {
    let (limit, bare) = (settings.megabytes * MEGABYTE, bare(clip));
    let place = clip.file.beside(&format!("{}.mp4", small_name(clip)))?;
    let (bare, tell) = (&bare, &tell);
    let work = |encoder: &'static str| {
        let by = move |path: String| async move {
            let command_for = |smaller: &Smaller| shrunk(bare, &MP4, encoder, smaller, None);
            make_below(&path, limit, share, command_for, tell).await
        };
        place.write_by(by, Writes::default())
    };
    with_encoder(settings.codec, settings.uses_card, work).await
}

/// Makes a video of the chosen quality.
async fn shrink_to(clip: &Clip, settings: Settings, tell: Tell) -> Done<Item> {
    // Few other types can have all that is in an MKV.
    let (kind, to) = if clip.file.kind() == "mkv" {
        ("mkv", &MKV)
    } else {
        ("mp4", &MP4)
    };
    let place = clip.file.beside(&format!("{}.{kind}", small_name(clip)))?;
    let smaller = of_quality(settings.quality, settings.side, to);
    let tell = &tell;
    let work = |encoder: &'static str| {
        let command = shrunk(clip, to, encoder, &smaller, None);
        let by = move |path: String| async move { make_smaller(&path, clip, command, tell).await };
        place.write_by(by, Writes::default())
    };
    with_encoder(settings.codec, settings.uses_card, work).await
}

fn small_name(clip: &Clip) -> String {
    say!("{name} small", name = clip.file.stem())
}
